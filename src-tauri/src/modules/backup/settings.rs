//! `backup.settings` in the core `settings` table.

use std::path::Path;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::core::error::{AppError, AppResult};

pub const KEY: &str = "backup.settings";
const MAX_PATH: usize = 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct BackupSettings {
    /// Daily automatic backups (on by default).
    pub enabled: bool,
    /// Optional second destination: a folder (Google Drive for desktop, an external drive…).
    pub folder: Option<String>,
    /// Optional Google account whose Drive receives a copy in "Dossier Backups".
    pub drive_account: Option<String>,
}

impl Default for BackupSettings {
    fn default() -> Self {
        Self { enabled: true, folder: None, drive_account: None }
    }
}

/// The settings to change; a field left out stays as it is.
#[derive(Debug, Default, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BackupSettingsPatch {
    pub enabled: Option<bool>,
    /// "" stops the second copy.
    pub folder: Option<String>,
    /// "" stops the Drive upload.
    pub drive_account: Option<String>,
}

impl BackupSettingsPatch {
    /// `current` with this patch's fields laid over it. Not yet validated.
    pub fn over(&self, current: BackupSettings) -> BackupSettings {
        BackupSettings {
            enabled: self.enabled.unwrap_or(current.enabled),
            folder: self.folder.clone().or(current.folder),
            drive_account: self.drive_account.clone().or(current.drive_account),
        }
    }
}

pub fn load(c: &Connection) -> BackupSettings {
    crate::core::settings::get(c, KEY).unwrap_or_default()
}

pub fn save(c: &Connection, s: &BackupSettings) -> AppResult<()> {
    crate::core::settings::put(c, KEY, s)
}

/// A disconnected Google account can no longer receive backups: stop sending them.
pub fn forget_drive_account(c: &Connection, email: &str) -> AppResult<()> {
    let s = load(c);
    if s.drive_account.as_deref() == Some(email) {
        save(c, &BackupSettings { drive_account: None, ..s })?;
    }
    Ok(())
}

fn blank_to_none(s: &Option<String>) -> Option<String> {
    s.as_ref().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// Validate settings coming from the webview. The folder must be an existing,
/// absolute directory; the account must look like an email (the caller checks
/// it is a connected Google account).
pub fn validate(s: &BackupSettings) -> AppResult<BackupSettings> {
    let folder = blank_to_none(&s.folder);
    if let Some(f) = &folder {
        let p = Path::new(f);
        if f.len() > MAX_PATH || !p.is_absolute() {
            return Err(AppError::invalid("Choose a full folder path, such as one picked with “Also copy to folder…”."));
        }
        if !p.is_dir() {
            return Err(AppError::invalid(format!("The folder {f} does not exist or is not reachable.")));
        }
    }
    let drive_account = blank_to_none(&s.drive_account).map(|e| e.to_lowercase());
    if let Some(e) = &drive_account {
        if !crate::core::validate::is_email(e) {
            return Err(AppError::invalid("Pick one of your connected Google accounts for Drive backups."));
        }
    }
    Ok(BackupSettings { enabled: s.enabled, folder, drive_account })
}

#[cfg(test)]
mod tests {
    use super::*;
    

    #[test]
    fn defaults_round_trip_and_validation() {
        let db = crate::modules::test_db();
        db.with(|c| {
            assert_eq!(load(c), BackupSettings::default());
            let tmp = std::env::temp_dir().to_string_lossy().to_string();
            let s = validate(&BackupSettings {
                enabled: true,
                folder: Some(format!("  {tmp}  ")),
                drive_account: Some(" Me@Example.com ".into()),
            })?;
            assert_eq!(s.folder.as_deref(), Some(tmp.as_str()));
            assert_eq!(s.drive_account.as_deref(), Some("me@example.com"));
            save(c, &s)?;
            assert_eq!(load(c), s);
            Ok(())
        })
        .unwrap();
        assert!(validate(&BackupSettings { folder: Some("relative/path".into()), ..Default::default() }).is_err());
        assert!(validate(&BackupSettings { folder: Some("/no/such/dossier/folder".into()), ..Default::default() }).is_err());
        assert!(validate(&BackupSettings { drive_account: Some("nope".into()), ..Default::default() }).is_err());
        assert_eq!(validate(&BackupSettings { folder: Some("  ".into()), ..Default::default() }).unwrap().folder, None);
    }

    #[test]
    fn a_disconnected_drive_account_is_forgotten() {
        let db = crate::modules::test_db();
        db.with(|c| {
            save(c, &BackupSettings { drive_account: Some("me@x.com".into()), ..Default::default() })?;
            forget_drive_account(c, "other@x.com")?;
            assert_eq!(load(c).drive_account.as_deref(), Some("me@x.com"));
            forget_drive_account(c, "me@x.com")?;
            assert_eq!(load(c), BackupSettings::default());
            Ok(())
        })
        .unwrap();
    }
}
