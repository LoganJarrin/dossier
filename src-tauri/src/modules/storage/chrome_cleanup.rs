//! The monthly Chrome cleanup: about every 30 days Dossier deletes Chrome's
//! old update copies (`chrome_clones`), keeping the newest, and sends a quiet
//! notification when it freed something. The Settings → Storage switch
//! (`storage.chromeCleanup`, on unless turned off) and "Clean now" button
//! live here. The last run is kept in settings so the 30 days survive
//! restarts. Like a manual cleanup, a run never overlaps a scan or another
//! cleanup, logs what it freed and drops the deleted copies from the cached
//! scan.

use std::time::Duration;

use chrono::{DateTime, Utc};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use super::chrome_clones;
use super::clean::update_cache;
use super::run::StorageState;
use super::script::format_bytes;
use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::jobs;
use crate::core::quiet::NotifyKind;
use crate::core::settings;
use crate::core::time::now_rfc3339;
use crate::core::AppState;

/// Settings key: `false` turns the monthly cleanup off.
pub const ENABLED_KEY: &str = "storage.chromeCleanup";
/// Settings key: the last run, as [`LastRun`].
pub const LAST_KEY: &str = "storage.chromeCleanupLast";
pub const JOB: &str = "storage.chrome_cleanup";
const FIRST_CHECK: Duration = Duration::from_secs(10 * 60);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 3600);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastRun {
    /// RFC 3339.
    pub at: String,
    pub count: u32,
    pub bytes: u64,
}

/// What Settings → Storage shows about the monthly Chrome cleanup.
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ChromeCleanupStatus {
    /// Chrome leaves these copies only on macOS.
    pub supported: bool,
    /// When the cleanup last ran (RFC 3339), automatically or by "Clean now".
    pub last_run: Option<String>,
    pub last_count: u32,
    pub last_bytes: u64,
}

/// One cleanup run's result.
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ChromeCleanupRun {
    /// Copies deleted.
    pub count: u32,
    pub bytes: u64,
    /// One sentence per copy that could not be deleted.
    pub errors: Vec<String>,
}

pub fn enabled(c: &Connection) -> bool {
    settings::get(c, ENABLED_KEY).unwrap_or(true)
}

pub fn last_run(c: &Connection) -> Option<LastRun> {
    settings::get(c, LAST_KEY)
}

fn parse(at: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(at).ok().map(|t| t.with_timezone(&Utc))
}

/// The notification title, only when something was freed (pure).
pub fn notice(count: u32, bytes: u64) -> Option<String> {
    let noun = if count == 1 { "copy" } else { "copies" };
    (count > 0).then(|| format!("Cleared {count} old Chrome update {noun} ({})", format_bytes(bytes)))
}

/// Delete the old copies now, record the run and drop them from the cached
/// scan. Refused with a conflict while a scan or another cleanup runs.
async fn clean(app: &AppHandle, db: &Db) -> AppResult<ChromeCleanupRun> {
    let _running = app.state::<StorageState>().begin_clean()?;
    let done = match chrome_clones::base() {
        Some(base) => tokio::task::spawn_blocking(move || chrome_clones::delete_old(&base)).await?,
        None => chrome_clones::Deleted::default(),
    };
    let run = ChromeCleanupRun { count: done.removed.len() as u32, bytes: done.bytes(), errors: done.errors.clone() };
    let last = LastRun { at: now_rfc3339(), count: run.count, bytes: run.bytes };
    db.call(move |c| settings::put(c, LAST_KEY, &last)).await?;
    let forget = done.removed.iter().map(|l| l.path.to_string_lossy().into_owned()).collect();
    update_cache(db, Vec::new(), forget).await?;
    log::info!("storage: Chrome cleanup deleted {} old copies, {} bytes", run.count, run.bytes);
    Ok(run)
}

/// Whether the scheduled run is due: switched on, on macOS, 30 days on.
async fn is_due(db: &Db) -> AppResult<bool> {
    if !cfg!(target_os = "macos") {
        return Ok(false);
    }
    let (on, last) = db.read(|c| Ok((enabled(c), last_run(c)))).await?;
    Ok(on && chrome_clones::due(last.and_then(|l| parse(&l.at)), Utc::now()))
}

async fn tick(app: &AppHandle, db: &Db) -> AppResult<()> {
    // Checked again here: the job runs when the `ready` check itself fails.
    if !is_due(db).await? {
        return Ok(());
    }
    let run = match clean(app, db).await {
        Ok(r) => r,
        // A scan or a cleanup is running; the next tick tries again.
        Err(AppError::Conflict(_)) => return Ok(()),
        Err(e) => return Err(e),
    };
    for e in &run.errors {
        log::warn!("storage: Chrome cleanup: {e}");
    }
    if let Some(title) = notice(run.count, run.bytes) {
        crate::core::notify::notify(app, NotifyKind::Other, &title, "Dossier kept the newest copy, the one Chrome runs from.");
    }
    Ok(())
}

/// Check every few hours, starting 10 minutes after launch, and run when due.
pub fn spawn_schedule(app: AppHandle, db: Db) {
    let schedule = jobs::Every { first: FIRST_CHECK, every: CHECK_EVERY, needs_network: false };
    let ready_db = db.clone();
    jobs::spawn_when(
        JOB,
        schedule,
        move || {
            let db = ready_db.clone();
            async move { is_due(&db).await }
        },
        move || {
            let (app, db) = (app.clone(), db.clone());
            async move { tick(&app, &db).await }
        },
    );
}

#[tauri::command]
#[specta::specta]
pub async fn storage_chrome_status(state: State<'_, AppState>) -> AppResult<ChromeCleanupStatus> {
    let last = state.db.read(|c| Ok(last_run(c))).await?;
    Ok(ChromeCleanupStatus {
        supported: cfg!(target_os = "macos"),
        last_run: last.as_ref().map(|l| l.at.clone()),
        last_count: last.as_ref().map_or(0, |l| l.count),
        last_bytes: last.as_ref().map_or(0, |l| l.bytes),
    })
}

/// "Clean now": delete Chrome's old update copies, keeping the newest.
#[tauri::command]
#[specta::specta]
pub async fn storage_chrome_clean_now(app: AppHandle, state: State<'_, AppState>) -> AppResult<ChromeCleanupRun> {
    if !cfg!(target_os = "macos") {
        return Err(AppError::invalid("Chrome leaves update copies only on macOS."));
    }
    let db = state.db.clone();
    jobs::guarded(JOB, jobs::Mode::Wait, clean(&app, &db))
        .await?
        .ok_or_else(|| AppError::Internal("the Chrome cleanup did not run".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at TEXT)").unwrap();
        c
    }

    #[test]
    fn on_by_default_and_last_run_round_trips() {
        let c = conn();
        assert!(enabled(&c), "on unless the owner turns it off");
        settings::put(&c, ENABLED_KEY, &false).unwrap();
        assert!(!enabled(&c));
        assert_eq!(last_run(&c), None);
        let last = LastRun { at: "2026-12-12T09:00:00.000Z".into(), count: 17, bytes: 16_900_000_000 };
        settings::put(&c, LAST_KEY, &last).unwrap();
        assert_eq!(last_run(&c), Some(last));
        assert!(parse("2026-12-12T09:00:00.000Z").is_some());
    }

    #[test]
    fn notice_only_when_something_was_freed() {
        assert_eq!(notice(0, 0), None);
        assert_eq!(notice(1, 1_200_000_000).as_deref(), Some("Cleared 1 old Chrome update copy (1.2 GB)"));
        assert_eq!(notice(17, 17_900_000_000).as_deref(), Some("Cleared 17 old Chrome update copies (17.9 GB)"));
    }
}
