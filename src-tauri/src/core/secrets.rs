//! OS keychain storage for tokens and API keys. Secret values never cross into
//! the webview: the frontend can only set, test for, or delete them.
//!
//! On macOS the legacy keychain trusts an app by its code signature. Dossier is
//! rebuilt often, and an ad-hoc signature changes with every build, so macOS
//! starts prompting for (or refusing) every read of an item an older build
//! created. docs/SIGNING.md explains the stable local signing identity that
//! avoids this; the error messages below point the user there.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::error::{AppError, AppResult};

/// The keychain service: the bundle identifier, as it has always been.
fn service() -> &'static str {
    super::app_id::get()
}
/// Throwaway entry written and removed by `health()`.
const HEALTH_PROBE: &str = "core.health_probe";
pub const SIGNING_DOC: &str = "docs/SIGNING.md";

/// `errSecItemNotFound`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;
/// OSStatus codes that mean "this build of Dossier may not read the item":
/// errSecUserCanceled, errSecNoAccessForItem, errSecAuthFailed,
/// errSecInteractionNotAllowed, errSecInteractionRequired.
const DENIAL_CODES: [i32; 5] = [-128, -25243, -25293, -25308, -25315];

/// Why a keychain call failed, reduced to what the user can act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeychainFailure {
    /// macOS refused to hand the item to this build (ACL denied, prompt
    /// cancelled, or the app's signature no longer matches the item's ACL).
    Denied,
    /// The keychain itself is locked, missing or read-only.
    Unavailable(String),
    /// The stored bytes are not text.
    Corrupt,
    /// Anything else, with the platform's own text.
    Other(String),
}

#[cfg(target_os = "macos")]
fn platform_code(err: &(dyn std::error::Error + Send + Sync + 'static)) -> Option<i32> {
    err.downcast_ref::<security_framework::base::Error>().map(|e| e.code())
}

#[cfg(not(target_os = "macos"))]
fn platform_code(_err: &(dyn std::error::Error + Send + Sync)) -> Option<i32> {
    None
}

/// A denial is recognised by its OSStatus when we have one, else by the
/// phrases macOS uses for those codes.
pub fn is_denial(code: Option<i32>, text: &str) -> bool {
    if let Some(c) = code {
        return DENIAL_CODES.contains(&c);
    }
    let t = text.to_ascii_lowercase();
    ["not correct", "cancel", "denied", "not allowed", "no access", "interaction"]
        .iter()
        .any(|needle| t.contains(needle))
}

pub fn classify(e: &keyring::Error) -> KeychainFailure {
    match e {
        keyring::Error::NoStorageAccess(inner) => KeychainFailure::Unavailable(inner.to_string()),
        keyring::Error::BadEncoding(_) | keyring::Error::BadDataFormat(..) => KeychainFailure::Corrupt,
        keyring::Error::PlatformFailure(inner) => {
            let text = inner.to_string();
            if is_denial(platform_code(inner.as_ref()), &text) {
                KeychainFailure::Denied
            } else {
                KeychainFailure::Other(text)
            }
        }
        other => KeychainFailure::Other(other.to_string()),
    }
}

/// One full sentence the UI can show as-is.
pub fn describe(f: &KeychainFailure) -> String {
    match f {
        KeychainFailure::Denied => format!(
            "macOS blocked Dossier from reading its saved login. Click Always Allow when prompted, or see {SIGNING_DOC}."
        ),
        KeychainFailure::Unavailable(detail) => format!(
            "The macOS keychain is not available right now ({detail}). Unlock your login keychain in Keychain Access and try again."
        ),
        KeychainFailure::Corrupt => {
            "The saved value in the keychain is not readable text. Remove it and save it again.".to_string()
        }
        KeychainFailure::Other(detail) => format!("The keychain reported an error: {detail}"),
    }
}

fn map(e: keyring::Error) -> AppError {
    AppError::Secret(describe(&classify(&e)))
}

fn check_name(name: &str) -> AppResult<()> {
    if name.is_empty() || name.len() > 200 {
        return Err(AppError::invalid("secret name must be 1–200 characters"));
    }
    Ok(())
}

fn entry(name: &str) -> AppResult<keyring::Entry> {
    check_name(name)?;
    keyring::Entry::new(service(), name).map_err(map)
}

/// After macOS refuses a read (the prompt was denied or dismissed), leave the
/// item alone this long so background syncs don't raise a prompt every minute.
const DENIAL_BACKOFF: Duration = Duration::from_secs(15 * 60);

/// What this process already knows about each item. Every read of a keychain
/// item can raise a macOS prompt, so each item is read at most once per launch;
/// Dossier is the only writer, and `set`/`delete` keep the memo current.
#[derive(Debug, Clone, PartialEq)]
enum Known {
    Value(Option<String>),
    Denied { at: Instant, message: String },
}

fn memo() -> &'static Mutex<HashMap<String, Known>> {
    static MEMO: OnceLock<Mutex<HashMap<String, Known>>> = OnceLock::new();
    MEMO.get_or_init(|| Mutex::new(HashMap::new()))
}

/// How many times each item was written this launch. A read remembers what
/// it found only if no write landed while it was reading, so a slow read
/// can't replace a value `set` just stored.
fn writes() -> &'static Mutex<HashMap<String, u64>> {
    static WRITES: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();
    WRITES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn write_count(name: &str) -> u64 {
    writes().lock().map(|w| w.get(name).copied().unwrap_or(0)).unwrap_or(0)
}

fn remember(name: &str, known: Known) {
    if let (Ok(mut w), Ok(mut m)) = (writes().lock(), memo().lock()) {
        *w.entry(name.to_string()).or_insert(0) += 1;
        m.insert(name.to_string(), known);
    }
}

/// Remember a read's result unless a write happened since `seen`.
fn remember_read(name: &str, seen: u64, known: Known) {
    if let (Ok(w), Ok(mut m)) = (writes().lock(), memo().lock()) {
        if w.get(name).copied().unwrap_or(0) == seen {
            m.insert(name.to_string(), known);
        }
    }
}

fn recall(name: &str, now: Instant) -> Option<AppResult<Option<String>>> {
    let m = memo().lock().ok()?;
    match m.get(name)? {
        Known::Value(v) => Some(Ok(v.clone())),
        Known::Denied { at, message } if now.duration_since(*at) < DENIAL_BACKOFF => {
            Some(Err(AppError::Secret(message.clone())))
        }
        Known::Denied { .. } => None,
    }
}

pub fn set(name: &str, value: &str) -> AppResult<()> {
    entry(name)?.set_password(value).map_err(map)?;
    remember(name, Known::Value(Some(value.to_string())));
    Ok(())
}

pub fn get(name: &str) -> AppResult<Option<String>> {
    check_name(name)?;
    if let Some(known) = recall(name, Instant::now()) {
        return known;
    }
    let seen = write_count(name);
    match entry(name)?.get_password() {
        Ok(v) => {
            remember_read(name, seen, Known::Value(Some(v.clone())));
            Ok(Some(v))
        }
        Err(keyring::Error::NoEntry) => {
            remember_read(name, seen, Known::Value(None));
            Ok(None)
        }
        Err(e) => {
            let denied = classify(&e) == KeychainFailure::Denied;
            let err = map(e);
            if denied {
                remember_read(name, seen, Known::Denied { at: Instant::now(), message: err.to_string() });
            }
            Err(err)
        }
    }
}

pub fn delete(name: &str) -> AppResult<()> {
    match entry(name)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => {
            remember(name, Known::Value(None));
            Ok(())
        }
        Err(e) => Err(map(e)),
    }
}

/// Forget remembered denials so the next read asks macOS again (Settings'
/// "Try again" and the keychain health check use this).
pub fn clear_denials() {
    if let Ok(mut m) = memo().lock() {
        m.retain(|_, k| !matches!(k, Known::Denied { .. }));
    }
}

/// Whether a value is saved, without reading it. On macOS this asks only for
/// the item's attributes, which the keychain ACL does not guard, so opening
/// Settings does not trigger an access prompt per field.
#[cfg(target_os = "macos")]
pub fn exists(name: &str) -> AppResult<bool> {
    use security_framework::item::{ItemClass, ItemSearchOptions};

    check_name(name)?;
    let mut search = ItemSearchOptions::new();
    search
        .class(ItemClass::generic_password())
        .service(service())
        .account(name)
        .load_attributes(true)
        .limit(1i64);
    match search.search() {
        Ok(found) => Ok(!found.is_empty()),
        Err(e) if e.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(false),
        Err(e) => Err(map(keyring::Error::PlatformFailure(Box::new(e)))),
    }
}

#[cfg(not(target_os = "macos"))]
pub fn exists(name: &str) -> AppResult<bool> {
    get(name).map(|v| v.is_some())
}

/// Result of a set/get/delete round trip on a throwaway entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SecretsHealth {
    pub ok: bool,
    pub message: String,
}

pub fn health_from(probe: AppResult<()>) -> SecretsHealth {
    match probe {
        Ok(()) => SecretsHealth { ok: true, message: "The keychain stored a test entry and read it back.".into() },
        Err(e) => SecretsHealth { ok: false, message: e.to_string() },
    }
}

fn probe() -> AppResult<()> {
    let value = format!("probe-{}", super::time::now_rfc3339());
    // Straight to the keychain, past the memo, so this really tests a read.
    let item = entry(HEALTH_PROBE)?;
    item.set_password(&value).map_err(map)?;
    let back = item.get_password().ok();
    item.delete_credential().map_err(map)?;
    if back.as_deref() == Some(value.as_str()) {
        Ok(())
    } else {
        Err(AppError::Secret("The keychain stored a test entry but read back a different value.".into()))
    }
}

/// Write, read and delete a throwaway entry so Settings can show whether this
/// build of Dossier is allowed to use the keychain at all.
pub fn health() -> SecretsHealth {
    clear_denials();
    health_from(probe())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn platform(msg: &str) -> keyring::Error {
        keyring::Error::PlatformFailure(Box::new(std::io::Error::other(msg)))
    }

    #[test]
    fn denial_codes_are_recognised() {
        for code in [-128, -25243, -25293, -25308, -25315] {
            assert!(is_denial(Some(code), ""), "code {code} should be a denial");
        }
        assert!(!is_denial(Some(ERR_SEC_ITEM_NOT_FOUND), ""));
        // A known code wins over the text.
        assert!(!is_denial(Some(-25291), "The user name or passphrase you entered is not correct."));
    }

    #[test]
    fn denial_is_recognised_from_macos_phrases_without_a_code() {
        let phrases = [
            "The user name or passphrase you entered is not correct.",
            "User canceled the operation.",
            "The operation was cancelled",
            "Access to this item is denied",
            "User interaction is not allowed.",
        ];
        for p in phrases {
            assert_eq!(classify(&platform(p)), KeychainFailure::Denied, "{p}");
        }
    }

    #[test]
    fn locked_or_missing_keychain_is_unavailable() {
        let e = keyring::Error::NoStorageAccess(Box::new(std::io::Error::other(
            "The specified keychain could not be found.",
        )));
        assert_eq!(classify(&e), KeychainFailure::Unavailable("The specified keychain could not be found.".into()));
    }

    #[test]
    fn unknown_failures_keep_the_platform_text() {
        assert_eq!(classify(&platform("Something odd")), KeychainFailure::Other("Something odd".into()));
        assert_eq!(classify(&keyring::Error::BadEncoding(vec![0xff])), KeychainFailure::Corrupt);
        assert!(matches!(classify(&keyring::Error::NoDefaultStore), KeychainFailure::Other(_)));
    }

    #[test]
    fn messages_are_full_sentences_that_point_to_the_fix() {
        let denied = describe(&KeychainFailure::Denied);
        assert!(denied.starts_with("macOS blocked Dossier"));
        assert!(denied.contains("Always Allow"));
        assert!(denied.contains(SIGNING_DOC));
        let unavailable = describe(&KeychainFailure::Unavailable("locked".into()));
        assert!(unavailable.contains("(locked)"));
        assert!(unavailable.ends_with('.'));
        assert!(describe(&KeychainFailure::Other("x".into())).contains("x"));
    }

    #[test]
    fn mapped_errors_serialise_as_secret_code_with_readable_message() {
        let err = map(platform("User canceled the operation."));
        assert_eq!(err.code(), "secret");
        assert_eq!(err.to_string(), describe(&KeychainFailure::Denied));
    }

    #[test]
    fn health_report_formats_both_outcomes() {
        assert_eq!(
            health_from(Ok(())),
            SecretsHealth { ok: true, message: "The keychain stored a test entry and read it back.".into() }
        );
        let bad = health_from(Err(AppError::Secret("nope".into())));
        assert!(!bad.ok);
        assert_eq!(bad.message, "nope");
    }

    #[test]
    fn a_read_that_overlaps_a_write_keeps_the_written_value() {
        let now = Instant::now();
        let seen = write_count("test.memo.race");
        remember("test.memo.race", Known::Value(Some("new".into()))); // `set` lands mid-read
        remember_read("test.memo.race", seen, Known::Value(Some("old".into())));
        assert_eq!(recall("test.memo.race", now).unwrap().unwrap(), Some("new".into()));
        let seen = write_count("test.memo.race");
        remember_read("test.memo.race", seen, Known::Value(Some("fresh".into())));
        assert_eq!(recall("test.memo.race", now).unwrap().unwrap(), Some("fresh".into()));
    }

    #[test]
    fn memo_answers_values_and_backs_off_after_a_denial() {
        let now = Instant::now();
        remember("test.memo.value", Known::Value(Some("v".into())));
        assert_eq!(recall("test.memo.value", now).unwrap().unwrap(), Some("v".into()));
        remember("test.memo.none", Known::Value(None));
        assert_eq!(recall("test.memo.none", now).unwrap().unwrap(), None);

        remember("test.memo.denied", Known::Denied { at: now, message: "blocked".into() });
        assert_eq!(recall("test.memo.denied", now).unwrap().unwrap_err().to_string(), "blocked");
        let later = now + DENIAL_BACKOFF + Duration::from_secs(1);
        assert!(recall("test.memo.denied", later).is_none(), "asks macOS again after the backoff");

        clear_denials();
        assert!(recall("test.memo.denied", now).is_none());
        assert!(recall("test.memo.value", now).is_some(), "values survive clear_denials");
        assert!(recall("test.memo.unknown", now).is_none());
    }

    #[test]
    fn names_are_validated_before_touching_the_keychain() {
        assert_eq!(check_name("").unwrap_err().code(), "invalid");
        assert_eq!(check_name(&"x".repeat(201)).unwrap_err().code(), "invalid");
        assert!(check_name("integrations.google.me@example.com").is_ok());
    }
}
