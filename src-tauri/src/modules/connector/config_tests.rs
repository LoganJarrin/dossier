use super::*;
use crate::modules::study::test_conn;

#[test]
fn endpoint_must_be_plain_https() {
    assert_eq!(normalise_endpoint("").unwrap(), "");
    assert_eq!(normalise_endpoint("  https://me.vercel.app/ ").unwrap(), "https://me.vercel.app");
    assert_eq!(normalise_endpoint("https://me.vercel.app/dossier").unwrap(), "https://me.vercel.app/dossier");
    for bad in [
        "http://me.vercel.app",
        "me.vercel.app",
        "https://me.vercel.app/?k=1",
        "https://me.vercel.app/#x",
        "https://user:pw@me.vercel.app",
        "ftp://me.vercel.app",
        "javascript:alert(1)",
    ] {
        assert!(normalise_endpoint(bad).is_err(), "{bad} should be refused");
    }
    let long = format!("https://{}.vercel.app", "a".repeat(250));
    assert!(normalise_endpoint(&long).is_err());
}

#[test]
fn ingest_url_appends_the_api_path() {
    assert_eq!(ingest_url("https://me.vercel.app"), "https://me.vercel.app/api/ingest");
    assert_eq!(ingest_url("https://me.vercel.app/"), "https://me.vercel.app/api/ingest");
}

#[test]
fn secrets_are_256_bit_url_safe_and_fresh() {
    let a = generate_secret().unwrap();
    let b = generate_secret().unwrap();
    assert_eq!(a.len(), 43, "32 bytes in unpadded base64");
    assert!(a.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    assert_ne!(a, b);
}

#[test]
fn settings_default_off_and_round_trip() {
    let c = test_conn();
    assert!(!enabled(&c));
    assert_eq!(endpoint(&c), "");
    assert!(last_push(&c).is_none());
    assert!(last_hash(&c).is_none());
    crate::core::settings::put(&c, KEY_ENABLED, &serde_json::json!(true)).unwrap();
    crate::core::settings::put(&c, KEY_ENDPOINT, &serde_json::json!("https://me.vercel.app")).unwrap();
    let entry = LastPush { at: "2026-10-06T03:00:00Z".into(), ok: true, message: "Sent 4 KB.".into(), bytes: Some(4000) };
    crate::core::settings::put(&c, KEY_LAST_PUSH, &serde_json::to_value(&entry).unwrap()).unwrap();
    assert!(enabled(&c));
    assert_eq!(endpoint(&c), "https://me.vercel.app");
    assert_eq!(last_push(&c), Some(entry));
}
