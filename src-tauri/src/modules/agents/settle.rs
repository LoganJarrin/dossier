//! Settle and snooze for the owner (commands), the rules that settle threads
//! on their own (7 days idle, or the PR merged; never a standing automation
//! thread, which the owner may still settle by hand), the wake job for snoozes,
//! and muting a snoozed thread's notifications. The writes are
//! `lifecycle`'s; a settle then hands the thread to `repo_lifecycle` for the
//! repo's settle script.

use std::time::Duration;

use chrono::{DateTime, Utc};
use rusqlite::Connection;
use tauri::{AppHandle, State};

use crate::core::db::Db;
use crate::core::error::AppResult;
use crate::core::jobs;
use crate::core::notify::notify;
use crate::core::quiet::NotifyKind;
use crate::core::AppState;

use super::help::model::Status as HelpStatus;
use super::lifecycle::{self, SettleReason};
use super::model::Thread;
use super::state::{ThreadState, ACTIVE_SQL};
use super::AgentsState;

/// A thread with no activity for this many days settles on its own.
pub const IDLE_DAYS: i64 = 7;
const WAKE_JOB: &str = "agents.snooze_wake";
const AUTO_SETTLE_JOB: &str = "agents.auto_settle";

/// What the auto-settle rules look at for one listed, unsettled thread.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettleFacts {
    /// A run is queued, live or paused.
    pub active_run: bool,
    /// The thread waits on a permission prompt.
    pub needs_you: bool,
    /// A help request is pending, approved or running.
    pub open_help: bool,
    /// Snoozed now; it gets its turn once it wakes.
    pub snoozed: bool,
    /// A standing automation thread (mail rule, CI, Dependabot): it stays
    /// visible however long it is quiet; the owner may still settle it.
    pub standing: bool,
    pub pr_merged: bool,
    /// Its newest activity (thread update or run), when readable.
    pub last_activity: Option<DateTime<Utc>>,
}

/// Why the rules would settle the thread now, if at all. Work in progress or
/// anything waiting on the owner always blocks it.
pub fn auto_settle_reason(f: &SettleFacts, now: DateTime<Utc>) -> Option<SettleReason> {
    if f.standing || f.active_run || f.needs_you || f.open_help || f.snoozed {
        return None;
    }
    if f.pr_merged {
        return Some(SettleReason::Merged);
    }
    match f.last_activity {
        Some(t) if now - t >= chrono::Duration::days(IDLE_DAYS) => Some(SettleReason::Idle),
        _ => None,
    }
}

fn parse_time(s: Option<String>) -> Option<DateTime<Utc>> {
    s.and_then(|s| DateTime::parse_from_rfc3339(&s).ok()).map(|t| t.with_timezone(&Utc))
}

/// Listed threads (not archived, not side chats) that aren't settled, with
/// their facts.
pub fn candidates(c: &Connection, now: DateTime<Utc>) -> AppResult<Vec<(String, SettleFacts)>> {
    let open_help = HelpStatus::OPEN.iter().map(|s| format!("'{}'", s.as_str())).collect::<Vec<_>>().join(",");
    let sql = format!(
        "SELECT t.id, t.state, t.snoozed_until, t.updated_at,
           (SELECT MAX(COALESCE(r.ended_at, r.started_at, r.created_at)) FROM agents_runs r WHERE r.thread_id = t.id),
           EXISTS(SELECT 1 FROM agents_runs r WHERE r.thread_id = t.id AND r.state IN ({ACTIVE_SQL})),
           EXISTS(SELECT 1 FROM agents_help_requests h WHERE h.thread_id = t.id AND h.status IN ({open_help})),
           COALESCE((SELECT m.pr_state = 'merged' FROM agents_thread_merge m WHERE m.thread_id = t.id), 0),
           {standing}
         FROM agents_threads t
         WHERE t.archived = 0 AND t.settled_at IS NULL AND t.side_of_thread_id IS NULL",
        standing = super::inbox::is_standing_sql("t")
    );
    let now_s = lifecycle::instant(now);
    let mut st = c.prepare(&sql)?;
    let rows = st.query_map([], |r| {
        let state: ThreadState = r.get(1)?;
        let snoozed: Option<String> = r.get(2)?;
        let updated = parse_time(r.get(3)?);
        let last_run = parse_time(r.get(4)?);
        Ok((
            r.get::<_, String>(0)?,
            SettleFacts {
                active_run: r.get(5)?,
                needs_you: state == ThreadState::NeedsYou,
                open_help: r.get(6)?,
                snoozed: snoozed.map(|s| s > now_s).unwrap_or(false),
                pr_merged: r.get(7)?,
                standing: r.get(8)?,
                last_activity: updated.max(last_run),
            },
        ))
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// The threads the rules settle at `now`.
pub fn due(c: &Connection, now: DateTime<Utc>) -> AppResult<Vec<(String, SettleReason)>> {
    Ok(candidates(c, now)?.into_iter().filter_map(|(id, f)| auto_settle_reason(&f, now).map(|r| (id, r))).collect())
}

/// One auto-settle pass; each settled thread's settle script follows.
pub async fn auto_settle(app: &AppHandle, db: &Db) -> AppResult<usize> {
    let settled = lifecycle::auto_settle(app, db, |c| due(c, Utc::now())).await?;
    for (id, reason) in &settled {
        log::info!("agents: settled thread {id} ({})", reason.as_str());
        super::repo_lifecycle::after_settled(db.clone(), id.clone());
    }
    Ok(settled.len())
}

/// The wake job (every minute) and the auto-settle job (hourly), on the
/// clock with no network.
pub fn start(app: AppHandle, db: Db) {
    let (app2, db2) = (app.clone(), db.clone());
    jobs::spawn(WAKE_JOB, jobs::Every { first: Duration::from_secs(20), every: Duration::from_secs(60), needs_network: false }, move || {
        let (app, db) = (app2.clone(), db2.clone());
        async move { lifecycle::wake_due(&app, &db).await }
    });
    jobs::spawn(AUTO_SETTLE_JOB, jobs::Every { first: Duration::from_secs(3 * 60), every: Duration::from_secs(60 * 60), needs_network: false }, move || {
        let (app, db) = (app.clone(), db.clone());
        async move { auto_settle(&app, &db).await }
    });
}

/// A notification about a thread, dropped while the thread is snoozed. A
/// failed read lets it through.
pub async fn notify_thread(app: &AppHandle, db: &Db, thread_id: &str, kind: NotifyKind, title: &str, body: &str) {
    let tid = thread_id.to_string();
    match db.read(move |c| lifecycle::is_snoozed(c, &tid, Utc::now())).await {
        Ok(true) => log::debug!("agents: notification muted, thread {thread_id} is snoozed: {title}"),
        Ok(false) => notify(app, kind, title, body),
        Err(e) => {
            log::warn!("agents: could not read the snooze of {thread_id}: {e}");
            notify(app, kind, title, body);
        }
    }
}

/// Settle (true) or un-settle a thread. A settle runs the repo's settle
/// script once the Undo window has passed.
#[tauri::command]
#[specta::specta]
pub async fn agents_thread_settle(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String, settled: bool) -> AppResult<Thread> {
    if !settled {
        return lifecycle::unsettle_thread(&agents.app, &state.db, thread_id).await;
    }
    if agents.supervisor.live_run(&thread_id).is_some() {
        return Err(crate::core::error::AppError::Conflict("stop the agent before settling the thread".into()));
    }
    let thread = lifecycle::settle_thread(&agents.app, &state.db, thread_id, SettleReason::Owner).await?;
    super::repo_lifecycle::after_settled(state.db.clone(), thread.id.clone());
    Ok(thread)
}

/// Snooze a thread until `until` (RFC 3339; the webview's presets are in the
/// owner's time zone).
#[tauri::command]
#[specta::specta]
pub async fn agents_thread_snooze(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String, until: String) -> AppResult<Thread> {
    let until = lifecycle::parse_instant(&until)?;
    lifecycle::snooze(&agents.app, &state.db, thread_id, until).await
}

/// Wake a snoozed thread now, or clear the "woke up" marker once seen.
#[tauri::command]
#[specta::specta]
pub async fn agents_thread_wake(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String) -> AppResult<Thread> {
    lifecycle::wake(&agents.app, &state.db, thread_id).await
}

#[cfg(test)]
#[path = "settle_tests.rs"]
mod tests;
