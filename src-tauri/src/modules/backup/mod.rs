//! backup module: a daily, consistent snapshot of `dossier.sqlite3` (via
//! `VACUUM INTO`), zipped into `<app_data_dir>/backups/dossier-YYYY-MM-DD.sqlite3.zip`,
//! keeping the newest 14 daily and 8 weekly. Optional second copies go to a
//! user-chosen folder and/or a Google account's Drive ("Dossier Backups").
//! Restore is staged and applied on the next launch, before the database opens.
//!
//! Owns the `backup_log` table (migrations `backup_NNN_*`), the setting
//! `backup.settings` in the core table, and commands named `backup_*`.
//! Keychain secrets are not in SQLite, so they are never in a backup.
//! See docs/ARCHITECTURE.md.

pub mod archive;
pub mod commands;
pub mod naming;
pub mod restore;
pub mod retention;
pub mod run;
pub mod settings;

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager};

use crate::core::db::{Db, Migration};
use crate::core::error::AppResult;

pub use run::BackupState;

pub const MIGRATIONS: &[Migration] = &[Migration {
    name: "backup_001_log",
    sql: "CREATE TABLE backup_log (
            id INTEGER PRIMARY KEY,
            started_at TEXT NOT NULL,
            finished_at TEXT,
            file_name TEXT,
            bytes INTEGER,
            ok INTEGER NOT NULL DEFAULT 0,
            error TEXT,
            folder_error TEXT,
            drive_error TEXT
          );",
}];

/// Called from `lib.rs` before the database opens: swap in a restore that
/// was prepared before the last relaunch. Errors are logged by the caller
/// and the current database is left as it was.
pub fn apply_pending_restore(data_dir: &Path) -> AppResult<Option<String>> {
    let applied = restore::apply_pending(data_dir)?;
    if let Some(name) = &applied {
        log::info!("backup: restored {name}");
    }
    Ok(applied)
}

/// Register state, forget a Drive account when it is disconnected, and start
/// the daily schedule.
pub fn setup(app: &AppHandle, db: Db, data_dir: PathBuf) {
    app.manage(BackupState::new(data_dir));
    crate::modules::integrations::accounts::hooks::on_account_removed("backup", std::sync::Arc::new(settings::forget_drive_account));
    run::spawn_schedule(app.clone(), db);
}
