use super::*;

#[test]
fn issuer_ids_are_uuids() {
    assert!(is_issuer_id("57246542-96fe-1a63-e053-0824d011072a"));
    assert!(is_issuer_id("57246542-96FE-1A63-E053-0824D011072A"));
    assert!(!is_issuer_id("57246542-96fe-1a63-e053-0824d011072"));
    assert!(!is_issuer_id("57246542a96fe-1a63-e053-0824d011072a"));
    assert!(!is_issuer_id("zz246542-96fe-1a63-e053-0824d011072a"));
    assert!(!is_issuer_id(""));
    assert_eq!(check_issuer_id("  57246542-96FE-1A63-E053-0824D011072A ").unwrap(), "57246542-96fe-1a63-e053-0824d011072a");
}

#[test]
fn key_ids_are_ten_alphanumerics() {
    assert!(is_key_id("2X9R4HXF34"));
    assert!(!is_key_id("2X9R4HXF3"));
    assert!(!is_key_id("2X9R4HXF345"));
    assert!(!is_key_id("2X9R4-XF34"));
    assert_eq!(check_key_id(" 2x9r4hxf34 ").unwrap(), "2X9R4HXF34");
    assert!(check_key_id("AuthKey_2X9R4HXF34").is_err());
}

#[test]
fn pem_needs_both_markers() {
    assert!(normalise_pem("MIGTAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBHkwdwIBAQQg").is_err());
    assert!(normalise_pem("-----BEGIN EC PRIVATE KEY-----\nAAAA\n-----END EC PRIVATE KEY-----").is_err());
    assert!(normalise_pem("-----BEGIN PRIVATE KEY-----\n-----END PRIVATE KEY-----").is_err());
    assert!(normalise_pem("-----BEGIN PRIVATE KEY-----\n!!!not base64!!!\n-----END PRIVATE KEY-----").is_err());
}

#[test]
fn pem_is_trimmed_and_unix_lined() {
    let raw = "\r\n  -----BEGIN PRIVATE KEY-----\r\nAQID\r\nBAU=\r\n-----END PRIVATE KEY-----\r\n\r\n";
    let pem = normalise_pem(raw).unwrap();
    assert_eq!(pem, "-----BEGIN PRIVATE KEY-----\nAQID\nBAU=\n-----END PRIVATE KEY-----");
    assert_eq!(pem_to_der(&pem).unwrap(), vec![1, 2, 3, 4, 5]);
}

#[test]
fn errors_never_quote_the_key() {
    let secret_body = "c2VjcmV0LWtleS1ib2R5";
    let raw = format!("-----BEGIN PRIVATE KEY-----\n{secret_body}");
    let msg = normalise_pem(&raw).unwrap_err().to_string();
    assert!(!msg.contains(secret_body));
}

#[test]
fn oversized_input_is_refused() {
    let raw = "A".repeat(MAX_PEM_BYTES + 1);
    assert!(normalise_pem(&raw).is_err());
}

#[test]
fn configured_needs_all_three() {
    assert!(!Configured::default().complete());
    assert!(!Configured { issuer_id: true, key_id: true, private_key: false }.complete());
    assert!(Configured { issuer_id: true, key_id: true, private_key: true }.complete());
}
