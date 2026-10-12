//! `backup_*` commands: status, back up now, settings, Drive check, reveal
//! and restore.

use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use super::archive::{self, BackupFile};
use super::run::{self, BackupState};
use super::settings::{self, BackupSettings, BackupSettingsPatch};
use super::{naming, restore};
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;
use crate::modules::integrations::accounts;

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LastRun {
    pub started_at: String,
    pub finished_at: Option<String>,
    pub ok: bool,
    pub error: Option<String>,
    pub folder_error: Option<String>,
    pub drive_error: Option<String>,
}

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BackupStatus {
    pub last: Option<BackupFile>,
    pub count: usize,
    pub total_bytes: u64,
    pub stale: bool,
    pub running: bool,
    pub backups_dir: String,
    pub settings: BackupSettings,
    pub last_run: Option<LastRun>,
    /// A restore prepared for the next launch, by backup name.
    pub pending_restore: Option<String>,
    /// Connected Google accounts that can be picked for Drive backups.
    pub accounts: Vec<String>,
}

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DriveCheck {
    pub ok: bool,
    pub message: Option<String>,
}

fn last_run(c: &Connection) -> AppResult<Option<LastRun>> {
    Ok(c.query_row(
        "SELECT started_at, finished_at, ok, error, folder_error, drive_error
         FROM backup_log WHERE finished_at IS NOT NULL ORDER BY id DESC LIMIT 1",
        [],
        |r| {
            Ok(LastRun {
                started_at: r.get(0)?,
                finished_at: r.get(1)?,
                ok: r.get(2)?,
                error: r.get(3)?,
                folder_error: r.get(4)?,
                drive_error: r.get(5)?,
            })
        },
    )
    .optional()?)
}

async fn status(state: &AppState, b: &BackupState) -> AppResult<BackupStatus> {
    let dir = b.backups_dir();
    let d2 = dir.clone();
    let files = tokio::task::spawn_blocking(move || archive::list(&d2)).await??;
    let (cfg, last_run, emails) = state
        .db
        .call(|c| {
            let emails = accounts::store::list_accounts(c)?.into_iter().map(|a| a.email).collect::<Vec<_>>();
            Ok((settings::load(c), last_run(c)?, emails))
        })
        .await?;
    let newest = files.iter().max_by(|a, b| a.created_at.cmp(&b.created_at)).cloned();
    let failed = last_run.as_ref().map(|r| !r.ok).unwrap_or(false);
    let stale = run::is_stale(newest.as_ref().and_then(|f| run::parse_time(&f.created_at)), failed, chrono::Utc::now());
    Ok(BackupStatus {
        count: files.len(),
        total_bytes: files.iter().map(|f| f.bytes).sum(),
        last: newest,
        stale,
        running: b.is_running(),
        backups_dir: dir.to_string_lossy().to_string(),
        settings: cfg,
        last_run,
        pending_restore: restore::pending_name(&b.data_dir),
        accounts: emails,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn backup_status(state: State<'_, AppState>, b: State<'_, BackupState>) -> AppResult<BackupStatus> {
    status(&state, &b).await
}

#[tauri::command]
#[specta::specta]
pub async fn backup_list(b: State<'_, BackupState>) -> AppResult<Vec<BackupFile>> {
    let dir = b.backups_dir();
    tokio::task::spawn_blocking(move || archive::list(&dir)).await?
}

/// Back up now. Folder and Drive failures are reported in `lastRun`, not as
/// an error, because the local backup still succeeded.
#[tauri::command]
#[specta::specta]
pub async fn backup_now(app: AppHandle, state: State<'_, AppState>, b: State<'_, BackupState>) -> AppResult<BackupStatus> {
    run::run(&app, &state.db).await?;
    status(&state, &b).await
}

/// The stored settings with the patch laid over them, validated as a whole and saved.
fn patch_settings(c: &Connection, patch: &BackupSettingsPatch) -> AppResult<BackupSettings> {
    let next = settings::validate(&patch.over(settings::load(c)))?;
    if let Some(email) = &next.drive_account {
        if accounts::store::get_account(c, email)?.is_none() {
            return Err(AppError::invalid("That Google account is not connected; connect it under Integrations first."));
        }
    }
    settings::save(c, &next)?;
    Ok(next)
}

/// Reads, changes and saves inside one database call, so two changes made in
/// quick succession (a folder, then the Drive account) cannot undo each other.
#[tauri::command]
#[specta::specta]
pub async fn backup_settings_patch(state: State<'_, AppState>, patch: BackupSettingsPatch) -> AppResult<BackupSettings> {
    state.db.call(move |c| patch_settings(c, &patch)).await
}

/// Whether `email`'s sign-in carries the Drive scope. Never fails as a
/// command: the outcome is in the payload so Settings can show it inline.
#[tauri::command]
#[specta::specta]
pub async fn backup_drive_check(state: State<'_, AppState>, email: String) -> AppResult<DriveCheck> {
    if !crate::core::validate::is_email(&email) {
        return Err(AppError::invalid("That is not a valid account email."));
    }
    Ok(match accounts::drive_token(&state.db, &email).await {
        Ok(_) => DriveCheck { ok: true, message: None },
        Err(e) => DriveCheck { ok: false, message: Some(e.to_string()) },
    })
}

/// Show a backup (or the backups folder) in Finder / the file manager.
#[tauri::command]
#[specta::specta]
pub async fn backup_reveal(app: AppHandle, b: State<'_, BackupState>, name: Option<String>) -> AppResult<()> {
    let dir = b.backups_dir();
    std::fs::create_dir_all(&dir)?;
    let target = match name {
        Some(n) if naming::parse_archive(&n).is_some() => dir.join(n),
        Some(_) => return Err(AppError::invalid("that is not a Dossier backup file name")),
        None => {
            let d2 = dir.clone();
            let files = tokio::task::spawn_blocking(move || archive::list(&d2)).await??;
            files.first().map(|f| dir.join(&f.name)).unwrap_or(dir)
        }
    };
    app.opener()
        .reveal_item_in_dir(&target)
        .map_err(|e| AppError::External(format!("could not show {}: {e}", target.display())))
}

/// Prepare `name` for restore and relaunch; the swap happens before the
/// database opens on the next launch.
#[tauri::command]
#[specta::specta]
pub async fn backup_restore(app: AppHandle, b: State<'_, BackupState>, name: String) -> AppResult<()> {
    if b.is_running() {
        return Err(AppError::Conflict("Wait for the running backup to finish, then restore.".into()));
    }
    let (data, dir) = (b.data_dir.clone(), b.backups_dir());
    tokio::task::spawn_blocking(move || restore::prepare(&data, &dir, &name)).await??;
    log::info!("backup: restore prepared; relaunching");
    app.restart()
}

#[tauri::command]
#[specta::specta]
pub async fn backup_restore_cancel(b: State<'_, BackupState>) -> AppResult<()> {
    restore::cancel(&b.data_dir);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_settings_patch_keeps_the_fields_it_does_not_carry() {
        let db = crate::modules::test_db();
        db.with(|c| {
            let tmp = std::env::temp_dir().to_string_lossy().to_string();
            let s = patch_settings(c, &BackupSettingsPatch { folder: Some(tmp.clone()), ..Default::default() })?;
            assert_eq!((s.enabled, s.folder.as_deref()), (true, Some(tmp.as_str())));
            let s = patch_settings(c, &BackupSettingsPatch { enabled: Some(false), ..Default::default() })?;
            assert_eq!((s.enabled, s.folder.as_deref()), (false, Some(tmp.as_str())), "turning backups off keeps the folder chosen just before");
            let s = patch_settings(c, &BackupSettingsPatch { folder: Some(String::new()), ..Default::default() })?;
            assert_eq!(s, BackupSettings { enabled: false, folder: None, drive_account: None });
            assert_eq!(settings::load(c), s);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn a_refused_settings_patch_saves_nothing() {
        let db = crate::modules::test_db();
        db.with(|c| {
            let stranger = BackupSettingsPatch { enabled: Some(false), drive_account: Some("me@example.com".into()), ..Default::default() };
            assert!(patch_settings(c, &stranger).is_err(), "not a connected account");
            assert!(patch_settings(c, &BackupSettingsPatch { folder: Some("relative/path".into()), ..Default::default() }).is_err());
            assert_eq!(settings::load(c), BackupSettings::default());
            Ok(())
        })
        .unwrap();
    }
}
