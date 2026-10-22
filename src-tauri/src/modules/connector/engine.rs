//! When the connector publishes: shortly after launch, every 15 minutes
//! through `core::net::run_every` (about every 30 s while offline, so it runs
//! as soon as the network is back), and ~30 s after data changes. Changes are
//! noticed from calendar syncs (`integrations://updated`) and from
//! `watch::version`, which only writes to the tables the snapshot reads move;
//! the hash check in `push` turns writes that changed nothing it shows into a no-op.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::LazyLock;
use std::time::Duration;

use tauri::{AppHandle, Listener};
use tauri_specta::Event as _;
use tokio::sync::Notify;

use super::push::{self, Outcome};
use super::{config, watch};
use crate::core::db::Db;
use crate::core::jobs::{self, Mode};
use crate::core::error::{AppError, AppResult};
use crate::core::net::{is_network_app_error, run_every, Tick};

/// Emitted after every push attempt so Settings refreshes. No payload.
#[derive(Debug, Clone, serde::Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "connector://status")]
pub struct ConnectorStatusChanged;

const FIRST: Duration = Duration::from_secs(10);
const EVERY: Duration = Duration::from_secs(15 * 60);
pub const DEBOUNCE: Duration = Duration::from_secs(30);
const WATCH_EVERY: Duration = Duration::from_secs(60);

const JOB: &str = "connector";
static WAKE: LazyLock<Notify> = LazyLock::new(Notify::new);
/// `watch::version` as of the last check or push.
static SEEN: AtomicI64 = AtomicI64::new(0);
pub fn is_running() -> bool {
    jobs::is_running(JOB)
}

/// Ask for a debounced push.
pub fn request() {
    WAKE.notify_one();
}

pub fn start(app: AppHandle, db: Db) {
    let (a1, d1) = (app.clone(), db.clone());
    tauri::async_runtime::spawn(async move {
        run_every(FIRST, EVERY, || tick(&a1, &d1, Mode::Skip)).await;
    });
    let (a2, d2) = (app.clone(), db.clone());
    tauri::async_runtime::spawn(async move {
        loop {
            WAKE.notified().await;
            tokio::time::sleep(DEBOUNCE).await;
            // Waits for a running push, so a change during it is published after.
            let _ = tick(&a2, &d2, Mode::Wait).await;
        }
    });
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(WATCH_EVERY).await;
            if let Some(now) = data_version(&db).await {
                if SEEN.swap(now, Ordering::Relaxed) != now && enabled(&db).await {
                    request();
                }
            }
        }
    });
    app.listen(crate::modules::integrations::sync::IntegrationsUpdated::NAME, |_| request());
}

async fn data_version(db: &Db) -> Option<i64> {
    db.read(|c| watch::version(c)).await.ok()
}

async fn enabled(db: &Db) -> bool {
    db.read(|c| Ok(config::enabled(c))).await.unwrap_or(false)
}

fn emit(app: &AppHandle) {
    if let Err(e) = ConnectorStatusChanged.emit(app) {
        log::warn!("connector: status event failed: {e}");
    }
}

/// One scheduled or change-triggered publish. Never errors: the outcome is
/// recorded for Settings, and network failures retry soon.
async fn tick(app: &AppHandle, db: &Db, mode: Mode) -> Tick {
    if !enabled(db).await {
        return Tick::Done;
    }
    let Some(res) = jobs::guarded(JOB, mode, push::publish(db, false)).await.transpose() else {
        return Tick::Done;
    };
    match after_push(db, res).await {
        Ok(Outcome::Unchanged) => Tick::Done,
        Ok(Outcome::Pushed { .. }) => {
            emit(app);
            Tick::Done
        }
        Err(e) => {
            emit(app);
            log::warn!("connector: push failed: {e}");
            if is_network_app_error(&e) { Tick::NetworkFailed } else { Tick::Done }
        }
    }
}

/// "Push now" from Settings: always sends, even when nothing changed.
pub async fn push_now(app: &AppHandle, db: &Db) -> AppResult<Outcome> {
    if !enabled(db).await {
        return Err(AppError::invalid("The Claude connector is turned off. Turn it on first."));
    }
    let Some(res) = jobs::guarded(JOB, Mode::Skip, push::publish(db, true)).await.transpose() else {
        return Err(AppError::Conflict("A push is already running.".into()));
    };
    let res = after_push(db, res).await;
    emit(app);
    res
}

/// Record the data version the push saw.
async fn after_push(db: &Db, res: AppResult<(Outcome, i64)>) -> AppResult<Outcome> {
    let res = match res {
        Ok((outcome, seen)) => {
            SEEN.store(seen, Ordering::Relaxed);
            Ok(outcome)
        }
        Err(e) => {
            if let Some(now) = data_version(db).await {
                SEEN.store(now, Ordering::Relaxed);
            }
            Err(e)
        }
    };
    res
}
