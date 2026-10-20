use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use ring::rand::SystemRandom;
use ring::signature::{EcdsaKeyPair, KeyPair, UnparsedPublicKey, ECDSA_P256_SHA256_FIXED, ECDSA_P256_SHA256_FIXED_SIGNING};
use serde_json::Value;

use super::*;
use crate::modules::integrations::appstore::creds::{normalise_pem, pem_to_der, Credentials};

/// A throwaway P-256 key as Apple would ship it: PKCS#8 PEM, 64-column lines.
fn test_pem() -> (String, Vec<u8>) {
    let rng = SystemRandom::new();
    let doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
    let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, doc.as_ref(), &rng).unwrap();
    let b64 = STANDARD.encode(doc.as_ref());
    let lines: Vec<String> = b64.as_bytes().chunks(64).map(|c| String::from_utf8(c.to_vec()).unwrap()).collect();
    let pem = format!("-----BEGIN PRIVATE KEY-----\r\n{}\r\n-----END PRIVATE KEY-----\r\n", lines.join("\r\n"));
    (pem, pair.public_key().as_ref().to_vec())
}

fn creds(pem: &str) -> Credentials {
    Credentials {
        issuer_id: "57246542-96fe-1a63-e053-0824d011072a".into(),
        key_id: "2X9R4HXF34".into(),
        pkcs8_der: pem_to_der(&normalise_pem(pem).unwrap()).unwrap(),
    }
}

fn decode_part(part: &str) -> Value {
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(part).unwrap()).unwrap()
}

#[test]
fn signs_a_verifiable_es256_token() {
    let (pem, public) = test_pem();
    let c = creds(&pem);
    let token = sign(&c, 1_760_000_000).unwrap();
    let parts: Vec<&str> = token.split('.').collect();
    assert_eq!(parts.len(), 3);

    let header = decode_part(parts[0]);
    assert_eq!(header["alg"], "ES256");
    assert_eq!(header["kid"], "2X9R4HXF34");
    assert_eq!(header["typ"], "JWT");

    let claims = decode_part(parts[1]);
    assert_eq!(claims["iss"], "57246542-96fe-1a63-e053-0824d011072a");
    assert_eq!(claims["aud"], AUDIENCE);
    assert_eq!(claims["iat"], 1_760_000_000);
    assert_eq!(claims["exp"], 1_760_000_000 + LIFETIME_SECS);
    assert!(LIFETIME_SECS <= 20 * 60, "Apple rejects tokens that live longer than 20 minutes");

    let sig = URL_SAFE_NO_PAD.decode(parts[2]).unwrap();
    assert_eq!(sig.len(), 64, "JWS ES256 uses the fixed r‖s format");
    let signed = format!("{}.{}", parts[0], parts[1]);
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &public).verify(signed.as_bytes(), &sig).unwrap();
}

#[test]
fn caches_until_a_minute_before_expiry() {
    forget_cached();
    let (pem, _) = test_pem();
    let c = creds(&pem);
    let t0 = 1_760_000_000;
    let first = token(&c, t0).unwrap();
    assert_eq!(token(&c, t0 + 60).unwrap(), first);
    assert_eq!(token(&c, t0 + LIFETIME_SECS - REFRESH_MARGIN_SECS - 1).unwrap(), first);
    let renewed = token(&c, t0 + LIFETIME_SECS - REFRESH_MARGIN_SECS).unwrap();
    assert_ne!(renewed, first);
    forget_cached();
}

#[test]
fn freshness_margin() {
    assert!(still_fresh(100, 200));
    assert!(!still_fresh(140, 200));
    assert!(!still_fresh(300, 200));
}

#[test]
fn rejects_a_key_that_is_not_p256() {
    // Valid base64 and PEM markers, but not a PKCS#8 EC key.
    let der = STANDARD.decode("MC4CAQAwBQYDK2VwBCIEIJ+DYvh6SEqVTm50DFtMDoQikTmiCqirVv9mWG9qfSnF").unwrap();
    assert!(check_key(&der).is_err());
}
