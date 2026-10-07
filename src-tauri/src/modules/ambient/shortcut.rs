//! The global quick-capture shortcut (default ⌥Space). Registered from Rust
//! so it works while the main window is hidden; conflicts surface as a
//! readable error instead of a silent no-op.

use std::str::FromStr;

use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use super::{capture_window, settings, AmbientState};
use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};

const MAX_LEN: usize = 60;

/// Parse an accelerator such as `Alt+Space` or `CmdOrCtrl+Shift+K`.
pub fn parse(s: &str) -> AppResult<Shortcut> {
    let s = s.trim();
    if s.is_empty() || s.len() > MAX_LEN {
        return Err(AppError::invalid("Type a shortcut such as Alt+Space or CmdOrCtrl+Shift+K."));
    }
    Shortcut::from_str(s).map_err(|e| AppError::invalid(format!("'{s}' is not a shortcut I understand ({e}).")))
}

/// Human glyphs for a shortcut string: `Alt+Space` → `⌥ Space`.
pub fn pretty(s: &str) -> String {
    s.split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|part| match part.to_ascii_lowercase().as_str() {
            "cmdorctrl" | "commandorcontrol" | "cmdorcontrol" | "commandorctrl" => "⌘".to_string(),
            "cmd" | "command" | "super" | "meta" => "⌘".to_string(),
            "alt" | "option" => "⌥".to_string(),
            "shift" => "⇧".to_string(),
            "ctrl" | "control" => "⌃".to_string(),
            "space" => "Space".to_string(),
            "enter" | "return" => "↩".to_string(),
            "escape" | "esc" => "⎋".to_string(),
            "tab" => "⇥".to_string(),
            "backspace" => "⌫".to_string(),
            "delete" => "⌦".to_string(),
            "arrowup" | "up" => "↑".to_string(),
            "arrowdown" | "down" => "↓".to_string(),
            "arrowleft" | "left" => "←".to_string(),
            "arrowright" | "right" => "→".to_string(),
            other => {
                let key = other.strip_prefix("key").unwrap_or(other);
                let key = key.strip_prefix("digit").unwrap_or(key);
                key.to_uppercase()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Register `s` as the one ambient shortcut, replacing whatever was
/// registered before. Returns the trimmed accelerator string.
pub fn register(app: &AppHandle, s: &str) -> AppResult<String> {
    let shortcut = parse(s)?;
    let gs = app.global_shortcut();
    if let Err(e) = gs.unregister_all() {
        log::warn!("ambient: unregistering shortcuts failed: {e}");
    }
    gs.on_shortcut(shortcut, |app, _shortcut, event| {
        if event.state == ShortcutState::Pressed {
            capture_window::toggle(app);
        }
    })
    .map_err(|e| {
        AppError::invalid(format!(
            "{} could not be registered ({e}). Another app may already use it; try a different combination.",
            pretty(s)
        ))
    })?;
    Ok(s.trim().to_string())
}

/// Register the saved shortcut at startup. A failure is not fatal: it is
/// logged and kept for Settings to show next to the shortcut field.
pub fn register_saved(app: &AppHandle, db: &Db) {
    let saved = db.with(|c| Ok(settings::capture_shortcut(c))).unwrap_or_else(|_| settings::DEFAULT_SHORTCUT.into());
    if let Err(e) = register(app, &saved) {
        log::warn!("ambient: {e}");
        if let Ok(mut g) = app.state::<AmbientState>().shortcut_error.lock() {
            *g = Some(e.to_string());
        }
    }
}

/// Register first, then persist, so a conflicting combination is never
/// saved; on failure the previous shortcut is put back. `shortcut_error`
/// always says what is actually registered, and two changes at once run one
/// after the other.
pub async fn set(app: &AppHandle, db: &Db, s: String) -> AppResult<String> {
    static ONE_AT_A_TIME: std::sync::LazyLock<tokio::sync::Mutex<()>> = std::sync::LazyLock::new(|| tokio::sync::Mutex::new(()));
    let _turn = ONE_AT_A_TIME.lock().await;
    let previous = db.call(|c| Ok(settings::capture_shortcut(c))).await?;
    let normalised = match register(app, &s) {
        Ok(n) => n,
        Err(e) => {
            let restored = register(app, &previous);
            if let Err(again) = &restored {
                log::warn!("ambient: restoring the previous shortcut failed: {again}");
            }
            set_error(app, restored.err().map(|again| format!("No shortcut is set: {again}")));
            return Err(e);
        }
    };
    let stored = normalised.clone();
    if let Err(e) = db.call(move |c| crate::core::settings::put(c, settings::CAPTURE_SHORTCUT, &serde_json::Value::String(stored))).await {
        let _ = register(app, &previous);
        return Err(e);
    }
    set_error(app, None);
    Ok(normalised)
}

fn set_error(app: &AppHandle, error: Option<String>) {
    if let Ok(mut g) = app.state::<AmbientState>().shortcut_error.lock() {
        *g = error;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_uses_mac_glyphs() {
        assert_eq!(pretty("Alt+Space"), "⌥ Space");
        assert_eq!(pretty("CmdOrCtrl+Shift+K"), "⌘ ⇧ K");
        assert_eq!(pretty("Control+Option+KeyN"), "⌃ ⌥ N");
        assert_eq!(pretty("super+Digit1"), "⌘ 1");
    }

    #[test]
    fn parse_rejects_garbage_and_accepts_defaults() {
        assert!(parse("").is_err());
        assert!(parse("not a key").is_err());
        assert!(parse(&"a+".repeat(60)).is_err());
        assert!(parse(settings::DEFAULT_SHORTCUT).is_ok());
        assert!(parse("CmdOrCtrl+Shift+K").is_ok());
    }
}
