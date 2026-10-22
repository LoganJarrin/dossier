//! Connector settings (core `settings` table) and the push secret (keychain).

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::core::error::{AppError, AppResult};
use crate::core::secrets;

pub const KEY_ENABLED: &str = "connector.enabled";
pub const KEY_ENDPOINT: &str = "connector.endpoint";
pub const KEY_LAST_PUSH: &str = "connector.lastPush";
pub const KEY_LAST_HASH: &str = "connector.lastHash";
/// Keychain item holding the bearer secret the Vercel side checks.
pub const SECRET_NAME: &str = "connector.pushSecret";
pub const INGEST_PATH: &str = "/api/ingest";
const MAX_ENDPOINT_CHARS: usize = 200;

/// The outcome of the last push attempt (or skip).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LastPush {
    pub at: String,
    pub ok: bool,
    /// A full sentence for Settings.
    pub message: String,
    pub bytes: Option<usize>,
}

pub fn enabled(c: &Connection) -> bool {
    crate::core::settings::get(c, KEY_ENABLED).unwrap_or(false)
}

pub fn endpoint(c: &Connection) -> String {
    crate::core::settings::get(c, KEY_ENDPOINT).unwrap_or_default()
}

pub fn last_push(c: &Connection) -> Option<LastPush> {
    crate::core::settings::get(c, KEY_LAST_PUSH)
}

pub fn last_hash(c: &Connection) -> Option<String> {
    crate::core::settings::get(c, KEY_LAST_HASH)
}

/// Validate and normalise the deployment's base URL: `https://host[/path]`,
/// no query, fragment or credentials, no trailing slash. Empty clears it.
pub fn normalise_endpoint(raw: &str) -> AppResult<String> {
    let t = raw.trim().trim_end_matches('/');
    if t.is_empty() {
        return Ok(String::new());
    }
    let bad = || AppError::invalid("The connector address must be an https:// URL like https://my-dossier.vercel.app.");
    if t.len() > MAX_ENDPOINT_CHARS {
        return Err(bad());
    }
    let url = reqwest::Url::parse(t).map_err(|_| bad())?;
    let ok = url.scheme() == "https"
        && url.host_str().is_some_and(|h| !h.is_empty())
        && url.query().is_none()
        && url.fragment().is_none()
        && url.username().is_empty()
        && url.password().is_none();
    if !ok {
        return Err(bad());
    }
    Ok(t.to_string())
}

/// `<endpoint>/api/ingest`.
pub fn ingest_url(endpoint: &str) -> String {
    format!("{}{INGEST_PATH}", endpoint.trim_end_matches('/'))
}

/// 256 random bits, URL-safe base64 without padding (43 characters).
pub fn generate_secret() -> AppResult<String> {
    use base64::Engine;
    use ring::rand::SecureRandom;
    let mut bytes = [0u8; 32];
    ring::rand::SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| AppError::Internal("The system random source is unavailable.".into()))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}

/// Blocking keychain calls; run them on the blocking pool.
pub fn load_secret() -> AppResult<Option<String>> {
    secrets::get(SECRET_NAME)
}

pub fn store_secret(value: &str) -> AppResult<()> {
    secrets::set(SECRET_NAME, value)
}

pub fn has_secret() -> AppResult<bool> {
    secrets::exists(SECRET_NAME)
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
