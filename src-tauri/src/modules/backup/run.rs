//! One backup run (snapshot → prune → folder copy → Drive upload, each
//! logged) and the daily schedule.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, Local, Utc};
use rusqlite::{params, Connection};
use tauri::{AppHandle, Manager};
use tauri_specta::Event as _;

use super::archive::{self, BackupFile};
use super::restore::{BACKUPS_DIR, DB_FILE};
use super::{retention, settings};
use crate::core::db::Db;
use crate::core::jobs;
use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;
use crate::modules::integrations::accounts;
use crate::modules::integrations::google::drive;

/// Sent after every backup run so Settings refreshes. No payload.
#[derive(Debug, Clone, serde::Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "backup://updated")]
pub struct BackupUpdated;

const FIRST_CHECK: StdDuration = StdDuration::from_secs(45);
const CHECK_EVERY: StdDuration = StdDuration::from_secs(30 * 60);
const DUE_AFTER_HOURS: i64 = 24;
const STALE_AFTER_DAYS: i64 = 3;
const ZIP_MIME: &str = "application/zip";

/// Managed by Tauri next to `AppState`.
pub struct BackupState {
    pub data_dir: PathBuf,
    running: AtomicBool,
}

impl BackupState {
    pub fn new(data_dir: PathBuf) -> Self {
        Self { data_dir, running: AtomicBool::new(false) }
    }
    pub fn backups_dir(&self) -> PathBuf {
        self.data_dir.join(BACKUPS_DIR)
    }
    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join(DB_FILE)
    }
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }
}

/// Clears the running flag however the run ends.
struct Running<'a>(&'a AtomicBool);
impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// A backup is due when there is none or the newest is a day old.
pub fn is_due(last: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    last.map(|t| now - t >= Duration::hours(DUE_AFTER_HOURS)).unwrap_or(true)
}

/// Home shows a warning only when the newest backup is over three days old,
/// or when there is none and the last attempt failed.
pub fn is_stale(last: Option<DateTime<Utc>>, last_attempt_failed: bool, now: DateTime<Utc>) -> bool {
    match last {
        Some(t) => now - t > Duration::days(STALE_AFTER_DAYS),
        None => last_attempt_failed,
    }
}

pub fn parse_time(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Utc))
}

fn log_start(c: &Connection) -> AppResult<i64> {
    c.execute("INSERT INTO backup_log(started_at) VALUES (?1)", [now_rfc3339()])?;
    Ok(c.last_insert_rowid())
}

struct LogEnd {
    file: Option<BackupFile>,
    error: Option<String>,
    folder_error: Option<String>,
    drive_error: Option<String>,
}

fn log_end(c: &Connection, id: i64, e: &LogEnd) -> AppResult<()> {
    c.execute(
        "UPDATE backup_log SET finished_at = ?2, file_name = ?3, bytes = ?4, ok = ?5,
           error = ?6, folder_error = ?7, drive_error = ?8 WHERE id = ?1",
        params![
            id,
            now_rfc3339(),
            e.file.as_ref().map(|f| f.name.clone()),
            e.file.as_ref().map(|f| i64::try_from(f.bytes).unwrap_or(i64::MAX)),
            e.error.is_none(),
            e.error,
            e.folder_error,
            e.drive_error
        ],
    )?;
    // The log only needs recent history.
    c.execute("DELETE FROM backup_log WHERE id NOT IN (SELECT id FROM backup_log ORDER BY id DESC LIMIT 200)", [])?;
    Ok(())
}

/// Upload to the account's Drive and prune the "Dossier Backups" folder.
pub async fn upload_to_drive(db: &Db, email: &str, path: &Path, name: &str) -> AppResult<()> {
    let token = accounts::drive_token(db, email).await?;
    let folder = drive::ensure_folder(&token).await?;
    let p = path.to_path_buf();
    let data = tokio::task::spawn_blocking(move || archive::read_all(&p)).await??;
    let new_id = drive::upload(&token, &folder, name, ZIP_MIME, data).await?;
    let files = drive::list_children(&token, &folder).await?;
    let items: Vec<(String, String)> = files.into_iter().map(|f| (f.id, f.name)).collect();
    for id in retention::prune_named(&items, &new_id) {
        if let Err(e) = drive::delete(&token, &id).await {
            log::warn!("backup: could not delete an old Drive backup: {e}");
        }
    }
    Ok(())
}

/// Make today's backup now. Fails with `Conflict` if one is already running.
pub async fn run(app: &AppHandle, db: &Db) -> AppResult<BackupFile> {
    let st = app.state::<BackupState>();
    if st.running.swap(true, Ordering::SeqCst) {
        return Err(AppError::Conflict("A backup is already running.".into()));
    }
    let _guard = Running(&st.running);
    let cfg = db.call(|c| Ok(settings::load(c))).await?;
    let log_id = db.call(|c| log_start(c)).await?;
    let (db_path, dir) = (st.db_path(), st.backups_dir());
    let day = Local::now().date_naive();
    let made = tokio::task::spawn_blocking(move || {
        let f = archive::create(&db_path, &dir, day)?;
        if let Err(e) = archive::prune(&dir) {
            log::warn!("backup: pruning old backups failed: {e}");
        }
        Ok::<_, AppError>(f)
    })
    .await
    .map_err(AppError::from)
    .and_then(|r| r);

    let mut end = LogEnd { file: None, error: None, folder_error: None, drive_error: None };
    match &made {
        Ok(f) => {
            end.file = Some(f.clone());
            let path = st.backups_dir().join(&f.name);
            if let Some(folder) = cfg.folder.clone() {
                let p = path.clone();
                let res = tokio::task::spawn_blocking(move || archive::copy_to(&p, Path::new(&folder))).await;
                end.folder_error = match res {
                    Ok(Ok(())) => None,
                    Ok(Err(e)) => Some(e.to_string()),
                    Err(e) => Some(e.to_string()),
                };
            }
            if let Some(email) = cfg.drive_account.as_deref() {
                end.drive_error = upload_to_drive(db, email, &path, &f.name).await.err().map(|e| e.to_string());
            }
        }
        Err(e) => end.error = Some(e.to_string()),
    }
    if let Err(e) = db.call(move |c| log_end(c, log_id, &end)).await {
        log::warn!("backup: could not record the run: {e}");
    }
    let _ = BackupUpdated.emit(app);
    made
}

/// A backup the app closed during never finished; record it as failed so
/// it doesn't look unfinished forever.
pub fn close_interrupted(c: &Connection) -> AppResult<usize> {
    Ok(c.execute(
        "UPDATE backup_log SET finished_at = ?1, ok = 0, error = 'Dossier closed before this backup finished.'
         WHERE finished_at IS NULL",
        [now_rfc3339()],
    )?)
}

/// Check every half hour (first shortly after launch) and back up when the
/// newest backup is a day old.
pub fn spawn_schedule(app: AppHandle, db: Db) {
    tauri::async_runtime::spawn(async move {
        if let Err(e) = db.call(|c| close_interrupted(c)).await {
            log::warn!("backup: closing interrupted runs failed: {e}");
        }
        let schedule = jobs::Every { first: FIRST_CHECK, every: CHECK_EVERY, needs_network: false };
        jobs::spawn("backup.schedule", schedule, move || {
            let (app, db) = (app.clone(), db.clone());
            async move { tick(&app, &db).await }
        });
    });
}

async fn tick(app: &AppHandle, db: &Db) -> AppResult<()> {
    let cfg = db.call(|c| Ok(settings::load(c))).await?;
    let st = app.state::<BackupState>();
    if !cfg.enabled || st.is_running() {
        return Ok(());
    }
    let dir = st.backups_dir();
    let newest = tokio::task::spawn_blocking(move || archive::list(&dir)).await??;
    let last = newest.iter().filter_map(|f| parse_time(&f.created_at)).max();
    if is_due(last, Utc::now()) {
        run(app, db).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        parse_time(s).unwrap()
    }

    #[test]
    fn due_after_a_day_or_when_missing() {
        let now = at("2026-10-12T12:00:00Z");
        assert!(is_due(None, now));
        assert!(!is_due(Some(at("2026-10-11T12:00:01Z")), now));
        assert!(is_due(Some(at("2026-10-11T12:00:00Z")), now));
    }

    #[test]
    fn stale_after_three_days_or_after_a_first_failure() {
        let now = at("2026-10-12T12:00:00Z");
        assert!(!is_stale(Some(at("2026-10-09T12:00:00Z")), true, now));
        assert!(is_stale(Some(at("2026-10-09T11:59:00Z")), false, now));
        assert!(!is_stale(None, false, now));
        assert!(is_stale(None, true, now));
    }

    #[test]
    fn interrupted_backups_are_closed_as_failed() {
        let db = crate::modules::test_db();
        db.with(|c| {
            let id = log_start(c)?;
            assert_eq!(close_interrupted(c)?, 1);
            let (ok, done): (bool, Option<String>) =
                c.query_row("SELECT ok, finished_at FROM backup_log WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            assert!(!ok && done.is_some());
            assert_eq!(close_interrupted(c)?, 0);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn log_rows_record_outcomes() {
        let db = crate::modules::test_db();
        db.with(|c| {
            let id = log_start(c)?;
            let end = LogEnd { file: None, error: Some("disk full".into()), folder_error: None, drive_error: None };
            log_end(c, id, &end)?;
            let (ok, err): (bool, Option<String>) =
                c.query_row("SELECT ok, error FROM backup_log WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            assert!(!ok);
            assert_eq!(err.as_deref(), Some("disk full"));
            Ok(())
        })
        .unwrap();
    }
}
