//! The App Store Connect API token: an ES256 JWT signed with the team key,
//! valid for 10 minutes (Apple allows up to 20) and reused until about a
//! minute before it expires.
//!
//! Header `{alg: ES256, kid, typ: JWT}`; claims `{iss, iat, exp, aud:
//! "appstoreconnect-v1"}`. Signing uses `ring` with the fixed-width (r‖s)
//! signature format JWS requires.

use std::sync::Mutex;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ring::rand::SystemRandom;
use ring::signature::{EcdsaKeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
use serde_json::json;

use super::creds::Credentials;
use crate::core::error::{AppError, AppResult};

pub const AUDIENCE: &str = "appstoreconnect-v1";
pub const LIFETIME_SECS: i64 = 10 * 60;
/// Mint a new token once the cached one has less than this left.
pub const REFRESH_MARGIN_SECS: i64 = 60;

struct Cached {
    token: String,
    expires_at: i64,
    /// Issuer and key ID the token was made for.
    owner: String,
}

static CACHE: Mutex<Option<Cached>> = Mutex::new(None);

/// Whether a token expiring at `expires_at` can still be used at `now`.
pub fn still_fresh(now: i64, expires_at: i64) -> bool {
    now < expires_at - REFRESH_MARGIN_SECS
}

fn owner_of(c: &Credentials) -> String {
    format!("{}:{}", c.issuer_id, c.key_id)
}

/// Drop the cached token (after the key changes or is removed).
pub fn forget_cached() {
    if let Ok(mut g) = CACHE.lock() {
        *g = None;
    }
}

/// A valid token for these credentials, from the cache when it is fresh.
pub fn token(c: &Credentials, now: i64) -> AppResult<String> {
    let owner = owner_of(c);
    if let Ok(g) = CACHE.lock() {
        if let Some(t) = g.as_ref().filter(|t| t.owner == owner && still_fresh(now, t.expires_at)) {
            return Ok(t.token.clone());
        }
    }
    let token = sign(c, now)?;
    if let Ok(mut g) = CACHE.lock() {
        *g = Some(Cached { token: token.clone(), expires_at: now + LIFETIME_SECS, owner });
    }
    Ok(token)
}

fn key_pair(der: &[u8]) -> AppResult<EcdsaKeyPair> {
    EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, der, &SystemRandom::new()).map_err(|_| {
        AppError::invalid("The private key is not an App Store Connect key (P-256). Choose the .p8 file Apple downloaded.")
    })
}

/// Fail early when a key cannot sign, so a wrong file is refused on save.
pub fn check_key(der: &[u8]) -> AppResult<()> {
    key_pair(der).map(|_| ())
}

/// The unsigned `header.claims` part, base64url without padding.
pub fn signing_input(issuer_id: &str, key_id: &str, now: i64) -> String {
    let header = json!({ "alg": "ES256", "kid": key_id, "typ": "JWT" });
    let claims = json!({ "iss": issuer_id, "iat": now, "exp": now + LIFETIME_SECS, "aud": AUDIENCE });
    format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(header.to_string().as_bytes()),
        URL_SAFE_NO_PAD.encode(claims.to_string().as_bytes())
    )
}

/// A freshly signed token issued at `now` (Unix seconds).
pub fn sign(c: &Credentials, now: i64) -> AppResult<String> {
    let input = signing_input(&c.issuer_id, &c.key_id, now);
    let rng = SystemRandom::new();
    let sig = key_pair(&c.pkcs8_der)?
        .sign(&rng, input.as_bytes())
        .map_err(|_| AppError::Internal("Could not sign the App Store Connect token.".into()))?;
    Ok(format!("{input}.{}", URL_SAFE_NO_PAD.encode(sig.as_ref())))
}

#[cfg(test)]
#[path = "jwt_tests.rs"]
mod tests;
