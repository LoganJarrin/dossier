//! Usage guard, async glue used by the driver, supervisor and commands:
//! record what the CLI reports, pause a run stopped by a usage limit, requeue
//! paused runs when their reset has passed.

use serde::Serialize;
use tauri::AppHandle;
use tauri_specta::Event as _;

use crate::core::db::Db;
use crate::core::error::AppResult;

use super::lifecycle::{self, PauseReason};
use super::usage::{self, LimitInfo};
use super::usage_store::{self, epoch_to_rfc3339, now_epoch};

/// Pushed whenever the stored usage state changes; the status bar refetches.
/// Carries where the new state came from.
#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "agents://usage")]
pub struct UsageChanged(pub String);

/// Persist the latest limit state and tell the frontend.
pub async fn observe(app: &AppHandle, db: &Db, info: LimitInfo, source: &'static str) {
    let info = usage::with_estimated_reset(info, now_epoch());
    match db.call(move |c| usage_store::save(c, &info, source)).await {
        Ok(()) => {
            let _ = UsageChanged(source.to_string()).emit(app);
        }
        Err(e) => log::warn!("agents: saving usage state failed: {e}"),
    }
}

/// The run hit a usage limit: record the refusal, mark the run `paused_limit`
/// (worktree and session are kept) and schedule its resume. Returns the
/// resume time as RFC 3339 for the notification.
pub async fn pause(app: &AppHandle, db: &Db, run_id: i64, limit: Option<LimitInfo>) -> AppResult<String> {
    let now = now_epoch();
    let info = usage::with_estimated_reset(
        limit.unwrap_or_else(|| LimitInfo { status: "rejected".into(), ..Default::default() }),
        now,
    );
    let at = usage::resume_at(info.resets_at, now);
    observe(app, db, info, "result").await;
    let when = epoch_to_rfc3339(at).unwrap_or_default();
    let local = chrono::DateTime::parse_from_rfc3339(&when)
        .map(|d| d.with_timezone(&chrono::Local).format("%-I:%M %p").to_string())
        .unwrap_or_else(|_| when.clone());
    let note = format!("paused by a Claude usage limit; resumes after {local}");
    lifecycle::pause(app, db, run_id, PauseReason::Usage, at, note).await?;
    Ok(when)
}

/// Requeue every paused run whose resume time has passed (usage pauses only while auto-resume is on).
pub async fn resume_due(app: &AppHandle, db: &Db) -> AppResult<usize> {
    let ids = db.call(|c| usage_store::due_paused(c, now_epoch())).await?;
    let mut n = 0;
    for id in ids {
        if lifecycle::requeue(app, db, id).await? {
            n += 1;
        }
    }
    Ok(n)
}

