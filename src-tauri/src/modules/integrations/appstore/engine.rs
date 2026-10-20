//! The App Store Connect check: every 30 minutes while a key is saved (through
//! `core::net::run_every`, so it waits while offline and runs on reconnect),
//! and on "Check now". Each check stores one snapshot per app, compares it with
//! the previous one, and sends quiet-hours aware notifications for changes.

use std::time::Duration;

use tauri::{AppHandle, Manager};

use super::changes::{self, Notice};
use super::model::AppSnapshot;
use super::{api, creds, parse, store};
use crate::core::db::Db;
use crate::core::jobs;
use crate::core::error::{AppError, AppResult};
use crate::core::quiet::NotifyKind;
use crate::core::time::now_rfc3339;
use crate::core::AppState;
use crate::modules::integrations::sync::emit_updated;

/// Job name in `sync::KINDS` (lock, status, `integrations://updated` payload).
pub const KIND: &str = "appstore";
const FIRST: Duration = Duration::from_secs(75);
const EVERY: Duration = Duration::from_secs(30 * 60);
/// Each app costs two requests; Apple allows thousands an hour, this keeps a check small.
const MAX_APPS: usize = 20;

pub fn start(app: &AppHandle) {
    let app = app.clone();
    let db = app.state::<AppState>().db.clone();
    let schedule = jobs::Every { first: FIRST, every: EVERY, needs_network: true };
    jobs::spawn(KIND, schedule, move || {
        let (app, db) = (app.clone(), db.clone());
        async move { tick(&app, &db).await }
    });
}

/// One background check: nothing to do (and no keychain read) until all
/// three secrets are saved.
async fn tick(app: &AppHandle, db: &Db) -> AppResult<()> {
    if !creds::configured().await?.complete() {
        return Ok(());
    }
    let res = check(db).await;
    // Every run, so notices held for quiet hours go out once they end.
    announce(app, db).await;
    emit_updated(app, KIND);
    res.map(|_| ())
}

/// "Check now": waits for a running check instead of skipping.
pub async fn check_now(app: &AppHandle, db: &Db) -> AppResult<()> {
    if !creds::configured().await?.complete() {
        return Err(AppError::invalid(
            "Add the App Store Connect Issuer ID, Key ID and private key in Settings → Connected accounts first.",
        ));
    }
    let res = jobs::guarded(KIND, jobs::Mode::Wait, check(db)).await;
    emit_updated(app, KIND);
    res?;
    announce(app, db).await;
    Ok(())
}

/// Fetch every app, store the snapshots and return what changed.
async fn check(db: &Db) -> AppResult<Vec<Notice>> {
    let Some(creds) = creds::load().await? else {
        return Err(AppError::invalid("The App Store Connect key is not complete. Check Settings → Connected accounts."));
    };
    let checked_at = now_rfc3339();
    let mut snapshots = Vec::new();
    for app in api::apps(&creds).await?.into_iter().take(MAX_APPS) {
        let versions = api::versions(&creds, &app.id).await?;
        let builds = api::builds(&creds, &app.id).await?;
        snapshots.push(parse::snapshot(app, versions, builds, &checked_at));
    }
    db.call(move |c| save_and_compare(c, &snapshots)).await
}

fn save_and_compare(c: &mut rusqlite::Connection, snapshots: &[AppSnapshot]) -> AppResult<Vec<Notice>> {
    let mut notices = Vec::new();
    for s in snapshots {
        let prev = store::get(c, &s.app.id)?;
        notices.extend(changes::notices(prev.as_ref(), s));
    }
    // The snapshot and its notices are saved together, so a change is never
    // recorded as seen without a notice waiting to be shown.
    let tx = c.transaction()?;
    store::queue_notices(&tx, &notices)?;
    store::replace_rows(&tx, snapshots)?;
    tx.commit()?;
    Ok(notices)
}

/// Show waiting notices unless it is quiet hours; held ones stay queued.
async fn announce(app: &AppHandle, db: &Db) {
    let pending = match db.call(|c| store::pending_notices(c)).await {
        Ok(p) => p,
        Err(e) => return log::warn!("appstore: reading waiting notices failed: {e}"),
    };
    let items: Vec<(String, String)> = pending.iter().map(|(_, t, b)| (t.clone(), b.clone())).collect();
    let shown: Vec<_> =
        crate::core::notify::show_queued(app, NotifyKind::Other, &items).await.into_iter().map(|i| pending[i].0).collect();
    if shown.is_empty() {
        return;
    }
    if let Err(e) = db.call(move |c| store::mark_delivered(c, &shown)).await {
        log::warn!("appstore: marking notices shown failed: {e}");
    }
}
