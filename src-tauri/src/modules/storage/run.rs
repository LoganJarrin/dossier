//! Running a scan: one background-priority thread at a time, progress events,
//! cancel, saving the result, and the daily auto-rescan when space is low.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_specta::Event as _;

use super::model::Progress;
use super::{chrome_clones, fsmeta, privacy, scan, store, worktrees};
use crate::core::db::Db;
use crate::core::jobs;
use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;

/// Auto-rescan only below this share of free space…
pub const AUTO_FREE_RATIO: f64 = 0.15;
/// …and at most this often.
const AUTO_EVERY: chrono::Duration = chrono::Duration::hours(24);
const FIRST_CHECK: Duration = Duration::from_secs(120);
const CHECK_EVERY: Duration = Duration::from_secs(3600);

#[derive(Default)]
pub struct StorageState {
    running: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<Option<Progress>>>,
    cleaning: Arc<AtomicBool>,
    /// Held while checking and claiming a slot, so a scan and a cleanup can
    /// never both start.
    gate: Mutex<()>,
}

/// Clears the cleaning flag however a cleanup run ends.
pub struct CleaningGuard(Arc<AtomicBool>);

impl Drop for CleaningGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl StorageState {
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }
    pub fn is_cleaning(&self) -> bool {
        self.cleaning.load(Ordering::SeqCst)
    }
    /// Claim the one cleanup slot; refused while a scan or another cleanup runs.
    pub fn begin_clean(&self) -> AppResult<CleaningGuard> {
        let _gate = self.gate.lock().map_err(|_| AppError::Internal("storage state is unavailable".into()))?;
        if self.is_running() {
            return Err(AppError::Conflict("Wait for the scan to finish, then clean up.".into()));
        }
        if self.cleaning.swap(true, Ordering::SeqCst) {
            return Err(AppError::Conflict("A cleanup is already running.".into()));
        }
        Ok(CleaningGuard(self.cleaning.clone()))
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
    pub fn progress(&self) -> Option<Progress> {
        self.progress.lock().ok().and_then(|p| p.clone())
    }
}

/// How a scan ended; sent when it stops for any reason.
#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "storage://updated")]
#[serde(rename_all = "camelCase")]
pub struct Done {
    pub ok: bool,
    pub cancelled: bool,
    pub error: Option<String>,
}

pub fn home() -> AppResult<PathBuf> {
    dirs::home_dir().ok_or_else(|| AppError::Internal("Dossier could not find your home folder.".into()))
}

/// Clears the running flag and progress however the scan thread ends.
struct RunningGuard {
    running: Arc<AtomicBool>,
    progress: Arc<Mutex<Option<Progress>>>,
}

impl Drop for RunningGuard {
    fn drop(&mut self) {
        if let Ok(mut p) = self.progress.lock() {
            *p = None;
        }
        self.running.store(false, Ordering::SeqCst);
    }
}

/// Start a scan in the background. Refused while a scan or a cleanup runs.
/// `automatic` scans never enter private folders before a manual one has.
pub fn start(app: &AppHandle, db: Db, automatic: bool) -> AppResult<()> {
    let st = app.state::<StorageState>();
    {
        let _gate = st.gate.lock().map_err(|_| AppError::Internal("storage state is unavailable".into()))?;
        if st.is_cleaning() {
            return Err(AppError::Conflict("A cleanup is running; scan again once it finishes.".into()));
        }
        if st.running.swap(true, Ordering::SeqCst) {
            return Err(AppError::Conflict("A scan is already running.".into()));
        }
    }
    st.cancel.store(false, Ordering::SeqCst);
    let guard = RunningGuard { running: st.running.clone(), progress: st.progress.clone() };
    let (cancel, progress, app) = (st.cancel.clone(), st.progress.clone(), app.clone());
    let home = home()?;
    std::thread::Builder::new()
        .name("storage-scan".into())
        .spawn(move || {
            let _guard = guard;
            fsmeta::lower_thread_priority();
            let done = run_scan(&app, &db, home, automatic, &cancel, &progress);
            let _ = done.emit(&app);
        })
        .map_err(|e| AppError::Internal(format!("could not start the scan: {e}")))?;
    Ok(())
}

/// Whether this scan may enter private folders (read from settings).
fn private_allowed(db: &Db, automatic: bool) -> bool {
    tauri::async_runtime::block_on(db.call(|c| Ok((privacy::include_private(c), privacy::asked(c)))))
        .map(|(opt_in, asked)| privacy::scan_private(opt_in, asked, automatic))
        .unwrap_or(false)
}

fn run_scan(
    app: &AppHandle,
    db: &Db,
    home: PathBuf,
    automatic: bool,
    cancel: &AtomicBool,
    progress: &Mutex<Option<Progress>>,
) -> Done {
    let started = now_rfc3339();
    let include_private = private_allowed(db, automatic);
    let res = scan::scan(&home, include_private, cancel, |p| {
        if let Ok(mut slot) = progress.lock() {
            *slot = Some(p.clone());
        }
        let _ = p.emit(app);
    });
    let result = match res {
        Ok(Some(r)) => r,
        Ok(None) => return Done { ok: false, cancelled: true, error: None },
        Err(e) => {
            log::warn!("storage: scan failed: {e}");
            return Done { ok: false, cancelled: false, error: Some(format!("The scan could not read your home folder: {e}")) };
        }
    };
    let saved: AppResult<()> = tauri::async_runtime::block_on(async {
        let merged = db.call(|c| worktrees::merged_pr_paths(c)).await.unwrap_or_default();
        let super::model::ScanResult { tree, findings, files, unreadable } = result;
        let mut findings = worktrees::enrich(findings, &merged).await;
        findings.extend(chrome_clones::findings());
        let finished = now_rfc3339();
        let encoded = store::encode(&super::model::ScanResult { tree, findings, files, unreadable })?;
        db.call(move |c| {
            store::save(c, &started, &finished, &encoded)?;
            if include_private {
                privacy::mark_asked(c)?;
            }
            Ok(())
        })
        .await
    });
    match saved {
        Ok(()) => Done { ok: true, cancelled: false, error: None },
        Err(e) => {
            log::warn!("storage: saving the scan failed: {e}");
            Done { ok: false, cancelled: false, error: Some(format!("The scan finished but could not be saved: {e}")) }
        }
    }
}

pub fn auto_due(free: u64, total: u64, last_finished: Option<chrono::DateTime<chrono::Utc>>, now: chrono::DateTime<chrono::Utc>) -> bool {
    if total == 0 || (free as f64) / (total as f64) >= AUTO_FREE_RATIO {
        return false;
    }
    last_finished.is_none_or(|t| now - t >= AUTO_EVERY)
}

pub fn spawn_schedule(app: AppHandle, db: Db) {
    let schedule = jobs::Every { first: FIRST_CHECK, every: CHECK_EVERY, needs_network: false };
    jobs::spawn("storage.auto_rescan", schedule, move || {
        let (app, db) = (app.clone(), db.clone());
        async move { tick(&app, &db).await }
    });
}

async fn tick(app: &AppHandle, db: &Db) -> AppResult<()> {
    let st = app.state::<StorageState>();
    if st.is_running() || st.is_cleaning() {
        return Ok(());
    }
    let Some(disk) = fsmeta::disk(&home()?) else { return Ok(()) };
    let last = db
        .call(|c| {
            Ok(c.query_row("SELECT finished_at FROM storage_scans ORDER BY id DESC LIMIT 1", [], |r| r.get::<_, String>(0))
                .ok())
        })
        .await?;
    let last = last.and_then(|s| chrono::DateTime::parse_from_rfc3339(&s).ok()).map(|t| t.with_timezone(&chrono::Utc));
    if auto_due(disk.free, disk.total, last, chrono::Utc::now()) {
        log::info!("storage: free space is low; rescanning");
        start(app, db.clone(), true)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration as D, TimeZone, Utc};

    #[test]
    fn auto_rescan_only_when_low_and_stale() {
        let now = Utc.with_ymd_and_hms(2026, 10, 15, 12, 0, 0).unwrap();
        let gb = 1_000_000_000;
        assert!(auto_due(4 * gb, 228 * gb, None, now));
        assert!(auto_due(4 * gb, 228 * gb, Some(now - D::hours(25)), now));
        assert!(!auto_due(4 * gb, 228 * gb, Some(now - D::hours(3)), now), "at most daily");
        assert!(!auto_due(100 * gb, 228 * gb, None, now), "plenty of space");
        assert!(!auto_due(0, 0, None, now));
    }
}
