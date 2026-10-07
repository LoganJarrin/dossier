//! The ambient settings, stored as JSON in the core `settings` table. The
//! keep-awake and Dock badge switches sit under Settings → Agents, hence their
//! `agents.` keys.

use rusqlite::Connection;


pub const NOTCH_ENABLED: &str = "ambient.notchEnabled";
pub const CAPTURE_SHORTCUT: &str = "ambient.captureShortcut";
pub const KEEP_AWAKE_KEY: &str = "agents.keepAwake";
pub const DOCK_BADGE_KEY: &str = "agents.dockBadge";
/// Option+Space, in the `global-hotkey` accelerator syntax.
pub const DEFAULT_SHORTCUT: &str = "Alt+Space";

/// Whether the notch box is shown (default on; only meaningful on macOS).
pub fn notch_enabled(c: &Connection) -> bool {
    crate::core::settings::get(c, NOTCH_ENABLED).unwrap_or(true)
}

/// Whether Dossier keeps the Mac from idle sleep while an agent works (default on).
pub fn keep_awake(c: &Connection) -> bool {
    crate::core::settings::get(c, KEEP_AWAKE_KEY).unwrap_or(true)
}

/// Whether the Dock icon shows how many things need the owner (default on).
pub fn dock_badge(c: &Connection) -> bool {
    crate::core::settings::get(c, DOCK_BADGE_KEY).unwrap_or(true)
}

/// The quick-capture accelerator, e.g. `Alt+Space`.
pub fn capture_shortcut(c: &Connection) -> String {
    crate::core::settings::get::<String>(c, CAPTURE_SHORTCUT)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_SHORTCUT.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use crate::core::db::Db;

    fn db() -> Db {
        crate::modules::test_db()
    }

    #[test]
    fn defaults_apply_until_set() {
        let db = db();
        db.with(|c| {
            assert!(notch_enabled(c));
            assert!(keep_awake(c) && dock_badge(c));
            crate::core::settings::put(c, KEEP_AWAKE_KEY, &Value::Bool(false))?;
            crate::core::settings::put(c, DOCK_BADGE_KEY, &Value::Bool(false))?;
            assert!(!keep_awake(c) && !dock_badge(c));
            assert_eq!(capture_shortcut(c), DEFAULT_SHORTCUT);
            crate::core::settings::put(c, NOTCH_ENABLED, &Value::Bool(false))?;
            crate::core::settings::put(c, CAPTURE_SHORTCUT, &Value::String("CmdOrCtrl+Shift+K".into()))?;
            assert!(!notch_enabled(c));
            assert_eq!(capture_shortcut(c), "CmdOrCtrl+Shift+K");
            crate::core::settings::put(c, CAPTURE_SHORTCUT, &Value::String("   ".into()))?;
            assert_eq!(capture_shortcut(c), DEFAULT_SHORTCUT);
            Ok(())
        })
        .unwrap();
    }
}
