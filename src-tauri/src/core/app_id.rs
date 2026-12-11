//! The app's bundle identifier, from one source: the identifier Tauri was
//! built with (`tauri.conf.json`, or the git-ignored
//! `tauri.local.conf.json` that scripts/ship.sh merges over it), captured
//! first thing in setup. The keychain service, the agent cache folder, the
//! CLI's config path and the storage scan's own folders all derive from it.
//!
//! Before setup (unit tests) the identifier in the checked-in
//! `tauri.conf.json` stands in.

use std::sync::OnceLock;

static ID: OnceLock<String> = OnceLock::new();
static FALLBACK: OnceLock<String> = OnceLock::new();
static DIRS: OnceLock<HomeDirs> = OnceLock::new();

const CONF: &str = include_str!("../../tauri.conf.json");
/// Only if tauri.conf.json had no identifier, which tauri build refuses.
const LAST_RESORT: &str = "dossier";

/// Record the identifier the app was built with. Called once, at the top of
/// setup, before anything reads it.
pub fn set(id: &str) {
    if ID.set(id.to_string()).is_err() {
        log::warn!("app identifier set twice; keeping {}", get());
    }
}

/// The bundle identifier, e.g. `com.example.dossier`.
pub fn get() -> &'static str {
    ID.get().map(String::as_str).unwrap_or_else(fallback)
}

fn fallback() -> &'static str {
    FALLBACK.get_or_init(|| identifier_in(CONF).unwrap_or_else(|| LAST_RESORT.to_string()))
}

fn identifier_in(conf: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(conf).ok()?;
    v.get("identifier")?.as_str().map(str::to_string).filter(|s| !s.is_empty())
}

/// The app's own folders, relative to the home folder with `/` separators.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeDirs {
    pub caches: String,
    pub support: String,
    pub logs: String,
    /// The one cache folder agent runs may write (see agents::agent_env).
    pub agent_cache: String,
}

impl HomeDirs {
    pub fn for_id(id: &str) -> Self {
        let caches = format!("Library/Caches/{id}");
        HomeDirs {
            agent_cache: format!("{caches}/agent-cache"),
            caches,
            support: format!("Library/Application Support/{id}"),
            logs: format!("Library/Logs/{id}"),
        }
    }
}

/// [`HomeDirs`] for [`get`], built on first use (after setup in the app).
pub fn home_dirs() -> &'static HomeDirs {
    DIRS.get_or_init(|| HomeDirs::for_id(get()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_to_the_checked_in_identifier() {
        assert_eq!(fallback(), identifier_in(CONF).unwrap());
        assert!(!fallback().is_empty() && fallback() != LAST_RESORT);
        assert_eq!(get(), fallback(), "unit tests never call set");
    }

    #[test]
    fn identifier_is_read_from_tauri_config_json() {
        assert_eq!(identifier_in(r#"{"identifier": "com.example.app", "version": "1"}"#).as_deref(), Some("com.example.app"));
        assert_eq!(identifier_in(r#"{"identifier": ""}"#), None);
        assert_eq!(identifier_in(r#"{"productName": "x"}"#), None);
        assert_eq!(identifier_in("not json"), None);
    }

    #[test]
    fn home_dirs_derive_from_the_identifier() {
        let d = HomeDirs::for_id("com.example.app");
        assert_eq!(d.caches, "Library/Caches/com.example.app");
        assert_eq!(d.agent_cache, "Library/Caches/com.example.app/agent-cache");
        assert_eq!(d.support, "Library/Application Support/com.example.app");
        assert_eq!(d.logs, "Library/Logs/com.example.app");
        assert_eq!(home_dirs(), &HomeDirs::for_id(get()));
    }
}
