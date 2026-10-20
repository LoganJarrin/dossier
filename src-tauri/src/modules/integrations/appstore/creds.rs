//! The App Store Connect team key: Issuer ID, Key ID and the .p8 private key,
//! all in the keychain only. The PEM is read inside Rust, never returned to the
//! webview, logged, or written to disk or SQLite. Validation here is pure.

use base64::engine::general_purpose::STANDARD;
use base64::Engine;

use crate::core::error::{AppError, AppResult};
use crate::core::secrets;

pub const ISSUER_SECRET: &str = "integrations.asc.issuer_id";
pub const KEY_ID_SECRET: &str = "integrations.asc.key_id";
pub const PRIVATE_KEY_SECRET: &str = "integrations.asc.private_key";

const PEM_BEGIN: &str = "-----BEGIN PRIVATE KEY-----";
const PEM_END: &str = "-----END PRIVATE KEY-----";
/// A P-256 .p8 is about 250 bytes; anything far larger is not one.
pub const MAX_PEM_BYTES: usize = 8 * 1024;

/// Everything needed to sign a token. Never serialised.
pub struct Credentials {
    pub issuer_id: String,
    pub key_id: String,
    /// PKCS#8 DER decoded from the PEM.
    pub pkcs8_der: Vec<u8>,
}

/// Which of the three secrets are saved, without reading them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Configured {
    pub issuer_id: bool,
    pub key_id: bool,
    pub private_key: bool,
}

impl Configured {
    pub fn complete(&self) -> bool {
        self.issuer_id && self.key_id && self.private_key
    }
}

/// An Issuer ID is a UUID: 8-4-4-4-12 hex digits.
pub fn is_issuer_id(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    let lens = [8, 4, 4, 4, 12];
    parts.len() == 5
        && parts
            .iter()
            .zip(lens)
            .all(|(p, n)| p.len() == n && p.chars().all(|c| c.is_ascii_hexdigit()))
}

/// A Key ID is 10 letters and digits (Apple shows them upper case).
pub fn is_key_id(s: &str) -> bool {
    s.len() == 10 && s.chars().all(|c| c.is_ascii_alphanumeric())
}

pub fn check_issuer_id(s: &str) -> AppResult<String> {
    let s = s.trim().to_lowercase();
    if is_issuer_id(&s) {
        Ok(s)
    } else {
        Err(AppError::invalid(
            "The Issuer ID should be a UUID like 57246542-96fe-1a63-e053-0824d011072a. Copy it from the top of the Integrations page in App Store Connect.",
        ))
    }
}

pub fn check_key_id(s: &str) -> AppResult<String> {
    let s = s.trim().to_uppercase();
    if is_key_id(&s) {
        Ok(s)
    } else {
        Err(AppError::invalid("The Key ID should be 10 letters and digits, like 2X9R4HXF34."))
    }
}

/// Normalise a pasted or read PEM (line endings, surrounding whitespace) and
/// check it is an unencrypted PKCS#8 private key. The error never quotes it.
pub fn normalise_pem(raw: &str) -> AppResult<String> {
    if raw.len() > MAX_PEM_BYTES {
        return Err(AppError::invalid("That file is too large to be an App Store Connect .p8 key."));
    }
    let pem = raw.replace("\r\n", "\n").replace('\r', "\n").trim().to_string();
    if !pem.starts_with(PEM_BEGIN) || !pem.ends_with(PEM_END) {
        return Err(AppError::invalid(
            "That is not a .p8 private key. It should start with -----BEGIN PRIVATE KEY----- and end with -----END PRIVATE KEY-----.",
        ));
    }
    pem_to_der(&pem)?;
    Ok(pem)
}

/// The DER bytes between the PEM markers.
pub fn pem_to_der(pem: &str) -> AppResult<Vec<u8>> {
    let start = pem.find(PEM_BEGIN).ok_or_else(bad_pem)? + PEM_BEGIN.len();
    let end = pem.rfind(PEM_END).ok_or_else(bad_pem)?;
    if end <= start {
        return Err(bad_pem());
    }
    let body: String = pem[start..end].chars().filter(|c| !c.is_whitespace()).collect();
    let der = STANDARD.decode(body.as_bytes()).map_err(|_| bad_pem())?;
    if der.is_empty() {
        return Err(bad_pem());
    }
    Ok(der)
}

fn bad_pem() -> AppError {
    AppError::invalid("The private key could not be read. Choose the .p8 file exactly as Apple downloaded it.")
}

/// Presence of each secret, from attributes only (no keychain prompt).
pub async fn configured() -> AppResult<Configured> {
    tokio::task::spawn_blocking(|| -> AppResult<Configured> {
        Ok(Configured {
            issuer_id: secrets::exists(ISSUER_SECRET)?,
            key_id: secrets::exists(KEY_ID_SECRET)?,
            private_key: secrets::exists(PRIVATE_KEY_SECRET)?,
        })
    })
    .await?
}

fn read(name: &'static str) -> AppResult<Option<String>> {
    Ok(secrets::get(name)?.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()))
}

/// Load and validate all three, or `None` when any is missing.
pub async fn load() -> AppResult<Option<Credentials>> {
    tokio::task::spawn_blocking(|| -> AppResult<Option<Credentials>> {
        let (Some(issuer), Some(key_id), Some(pem)) = (read(ISSUER_SECRET)?, read(KEY_ID_SECRET)?, read(PRIVATE_KEY_SECRET)?) else {
            return Ok(None);
        };
        Ok(Some(Credentials {
            issuer_id: check_issuer_id(&issuer)?,
            key_id: check_key_id(&key_id)?,
            pkcs8_der: pem_to_der(&pem)?,
        }))
    })
    .await?
}

/// Store a private key after checking it parses as a P-256 signing key.
pub async fn save_private_key(raw: String) -> AppResult<()> {
    let pem = normalise_pem(&raw)?;
    super::jwt::check_key(&pem_to_der(&pem)?)?;
    tokio::task::spawn_blocking(move || secrets::set(PRIVATE_KEY_SECRET, &pem)).await??;
    super::jwt::forget_cached();
    Ok(())
}

pub async fn delete_private_key() -> AppResult<()> {
    tokio::task::spawn_blocking(|| secrets::delete(PRIVATE_KEY_SECRET)).await??;
    super::jwt::forget_cached();
    Ok(())
}

#[cfg(test)]
#[path = "creds_tests.rs"]
mod tests;
