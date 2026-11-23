//! The one writer of run and thread lifecycle state: queueing runs, state
//! transitions, pauses and requeues, cancelling waiting runs, restart
//! recovery, archiving and permission prompts. Each sync function changes
//! the database (in a transaction where it touches several rows) and returns
//! what changed; the async wrappers here run it, then emit
//! `agents://thread-updated` once per change after the write committed.
//! Nothing else writes `agents_runs.state`, `agents_threads.state`,
//! `agents_threads.archived`, the settle and snooze fields, the pause fields
//! or permission states, and nothing else emits the thread-updated event.

mod permissions;
mod rewind;
mod runs;
mod settle;
mod threads;
#[cfg(test)]
mod tests;

use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use tauri::AppHandle;
use tauri_specta::Event as _;

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};

use super::model::Thread;
use super::state::{RunState, ThreadState};

pub use permissions::{ask_sync, claim_sync, pending as pending_permissions, session_rules_sync, settle_sync};
#[cfg(test)]
pub use permissions::PermState;
pub use runs::{
    append_to_queued, cancel_pending_sync, cancel_queued_sync, edit_queued_sync, launch_prompt, pause_sync, recover_after_restart, requeue_sync,
    run_anyway_sync, transition_sync, Pause, PauseReason,
};
#[cfg(test)]
pub use runs::{paused_reason, queue_run, MAX_RESTART_RESUMES};
pub use rewind::{last_run_id, rewind_sync, undo_rewind_sync, undoable, NewRewind};
#[cfg(test)]
pub use rewind::latest_rewind;
pub use settle::{instant, is_snoozed, parse_instant, SettleReason};
#[cfg(test)]
pub use settle::{settle_thread_sync, snooze_sync, unsettle_thread_sync, wake_due_sync, wake_sync};
pub use threads::{clear_session_sync, create_sync, merged_sync, queue_follow_up_sync, set_archived_sync, Lineage, NewThread};

/// Payload of `agents://thread-updated`: the thread, its newest run and the
/// thread's state after the change.
#[derive(Serialize, Clone, Debug, PartialEq, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "agents://thread-updated")]
#[serde(rename_all = "camelCase")]
pub struct ThreadUpdated {
    pub thread_id: String,
    pub run_id: i64,
    pub state: ThreadState,
}

impl ThreadUpdated {
    fn moved(thread_id: &str, run_id: i64, state: RunState) -> ThreadUpdated {
        ThreadUpdated { thread_id: thread_id.to_string(), run_id, state: state.into() }
    }
}

/// The thread as it stands, for changes that are not a run transition
/// (archive, a prompt appended, PR or CI state).
fn snapshot(c: &Connection, thread_id: &str) -> AppResult<ThreadUpdated> {
    c.query_row(
        "SELECT t.state, COALESCE((SELECT MAX(id) FROM agents_runs WHERE thread_id = t.id), 0) FROM agents_threads t WHERE t.id = ?1",
        [thread_id],
        |r| Ok(ThreadUpdated { thread_id: thread_id.to_string(), state: r.get(0)?, run_id: r.get(1)? }),
    )
    .optional()?
    .ok_or_else(|| AppError::not_found("thread"))
}

fn emit(app: &AppHandle, changed: &[ThreadUpdated]) {
    for ch in changed {
        if let Err(e) = ch.emit(app) {
            log::warn!("agents: could not emit an update for {}: {e}", ch.thread_id);
        }
    }
}

/// Run a lifecycle write on the database thread, then announce what changed.
async fn write<T, F>(app: &AppHandle, db: &Db, f: F) -> AppResult<T>
where
    T: Send + 'static,
    F: FnOnce(&Connection) -> AppResult<(T, Vec<ThreadUpdated>)> + Send + 'static,
{
    let (out, changed) = db.call(move |c| f(c)).await?;
    emit(app, &changed);
    Ok(out)
}

/// Move a run (and its thread) to `next`. False when the state machine
/// refused (e.g. the run was already cancelled).
pub async fn transition(app: &AppHandle, db: &Db, run_id: i64, next: RunState, error: Option<String>) -> AppResult<bool> {
    write(app, db, move |c| {
        let moved = transition_sync(c, run_id, next, error.as_deref())?;
        Ok((moved.is_some(), moved.into_iter().collect()))
    })
    .await
}

/// Pause a live run until `resume_at` (unix seconds). False when it can no longer pause.
pub async fn pause(app: &AppHandle, db: &Db, run_id: i64, reason: PauseReason, resume_at: i64, note: String) -> AppResult<bool> {
    write(app, db, move |c| {
        let moved = pause_sync(c, run_id, &Pause { reason, resume_at, note: &note })?;
        Ok((moved.is_some(), moved.into_iter().collect()))
    })
    .await
}

/// Move a paused run back to the queue. False when it was not paused.
pub async fn requeue(app: &AppHandle, db: &Db, run_id: i64) -> AppResult<bool> {
    write(app, db, move |c| {
        let moved = requeue_sync(c, run_id)?;
        Ok((moved.is_some(), moved.into_iter().collect()))
    })
    .await
}

/// "Run anyway": the thread's run waiting on the usage guard may start past
/// it; a paused one goes back to the queue. Returns the run id.
pub async fn run_anyway(app: &AppHandle, db: &Db, thread_id: String) -> AppResult<i64> {
    write(app, db, move |c| {
        let (run_id, moved) = run_anyway_sync(c, &thread_id)?;
        Ok((run_id, moved.into_iter().collect()))
    })
    .await
}

/// Cancel the thread's run that has not started (queued or paused).
pub async fn cancel_pending(app: &AppHandle, db: &Db, thread_id: String) -> AppResult<()> {
    write(app, db, move |c| Ok(((), cancel_pending_sync(c, &thread_id)?.into_iter().collect()))).await
}

/// Create a thread row and queue its first run.
pub async fn create_thread(app: &AppHandle, db: &Db, thread: NewThread, prompt: String) -> AppResult<Thread> {
    write(app, db, move |c| {
        let (t, changed) = create_sync(c, &thread, &prompt)?;
        Ok((t, vec![changed]))
    })
    .await
}

/// Queue a follow-up (with worktree-relative images) as a new run that resumes the session.
pub async fn queue_follow_up(app: &AppHandle, db: &Db, thread_id: String, prompt: String, images: Vec<String>) -> AppResult<Thread> {
    write(app, db, move |c| {
        let (t, changed) = queue_follow_up_sync(c, &thread_id, &prompt, &images)?;
        Ok((t, vec![changed]))
    })
    .await
}

/// Queue the follow-up `build` assembles (the composer's held messages plus
/// anything a finished process never read) in the same transaction, so rows
/// `build` takes come back if queueing is refused. None when `build` found nothing.
pub async fn queue_built_follow_up<F>(app: &AppHandle, db: &Db, thread_id: String, build: F) -> AppResult<Option<Thread>>
where
    F: FnOnce(&Connection) -> AppResult<Option<(String, Vec<String>)>> + Send + 'static,
{
    write(app, db, move |c| {
        let tx = c.unchecked_transaction()?;
        let Some((prompt, images)) = build(&*tx)? else { return Ok((None, Vec::new())) };
        let (t, changed) = queue_follow_up_sync(&tx, &thread_id, &prompt, &images)?;
        tx.commit()?;
        Ok((Some(t), vec![changed]))
    })
    .await
}

/// Change the prompt of the thread's queued run that never started.
pub async fn edit_queued(app: &AppHandle, db: &Db, thread_id: String, run_id: i64, prompt: String) -> AppResult<()> {
    write(app, db, move |c| Ok(((), vec![edit_queued_sync(c, &thread_id, run_id, &prompt)?]))).await
}

/// Take the thread's queued run that never started out of the queue.
pub async fn cancel_queued(app: &AppHandle, db: &Db, thread_id: String, run_id: i64) -> AppResult<()> {
    write(app, db, move |c| Ok(((), cancel_queued_sync(c, &thread_id, run_id)?.into_iter().collect()))).await
}

/// Announce changes a caller wrote through this module's sync functions
/// (rewind.rs runs its git steps between the write and the event).
pub fn announce(app: &AppHandle, changed: &[ThreadUpdated]) {
    emit(app, changed);
}

/// `/clear`: the thread's next run starts a new Claude session.
pub async fn clear_session(app: &AppHandle, db: &Db, thread_id: String) -> AppResult<Thread> {
    write(app, db, move |c| {
        let changed = clear_session_sync(c, &thread_id)?;
        Ok((super::store::get_thread(c, &thread_id)?, vec![changed]))
    })
    .await
}

/// Add `text` to a run still waiting in the queue; false when it left the
/// queue meanwhile.
pub async fn append(app: &AppHandle, db: &Db, run_id: i64, text: String) -> AppResult<Option<Thread>> {
    write(app, db, move |c| match append_to_queued(c, run_id, &text)? {
        Some(changed) => Ok((Some(super::store::get_thread(c, &changed.thread_id)?), vec![changed])),
        None => Ok((None, Vec::new())),
    })
    .await
}

/// Archive or unarchive a thread. Archiving refuses while a run is waiting
/// and then runs the archive side effects.
pub async fn set_archived(app: &AppHandle, db: &Db, thread_id: String, archived: bool) -> AppResult<()> {
    let tid = thread_id.clone();
    write(app, db, move |c| Ok(((), vec![set_archived_sync(c, &tid, archived)?]))).await?;
    if archived {
        on_archived(app, db, &thread_id).await;
    }
    Ok(())
}

/// The thread's PR merged: record it and archive the thread, with the
/// archive side effects.
pub async fn merged(app: &AppHandle, db: &Db, thread_id: String) -> AppResult<()> {
    let tid = thread_id.clone();
    write(app, db, move |c| Ok(((), vec![merged_sync(c, &tid)?]))).await?;
    on_archived(app, db, &thread_id).await;
    Ok(())
}

/// Archive a side chat. It has no preview, help requests or side chats of
/// its own, so the archive side effects are skipped (which also keeps
/// `on_archived` → close side chats → archive from recursing).
pub async fn archive_side_chat(app: &AppHandle, db: &Db, thread_id: String) -> AppResult<()> {
    write(app, db, move |c| Ok(((), vec![set_archived_sync(c, &thread_id, true)?]))).await
}

/// What happens once a thread is archived, however it got there: its local
/// preview stops, its terminals are killed, its help requests that never started are declined and
/// its open side chats close.
async fn on_archived(app: &AppHandle, db: &Db, thread_id: &str) {
    super::local_preview::stop_for_thread(app, thread_id);
    super::terminal::close_for_thread(app, thread_id);
    super::help::engine::thread_archived(app, db, thread_id).await;
    super::side::parent_archived(app, db, thread_id).await;
}

/// Settle a thread (the owner's choice, or a rule's).
pub async fn settle_thread(app: &AppHandle, db: &Db, thread_id: String, reason: SettleReason) -> AppResult<Thread> {
    write(app, db, move |c| {
        let changed = settle::settle_thread_sync(c, &thread_id, reason, chrono::Utc::now())?;
        Ok((super::store::get_thread(c, &thread_id)?, vec![changed]))
    })
    .await
}

/// Take a thread out of Settled.
pub async fn unsettle_thread(app: &AppHandle, db: &Db, thread_id: String) -> AppResult<Thread> {
    write(app, db, move |c| {
        let changed = settle::unsettle_thread_sync(c, &thread_id, chrono::Utc::now())?;
        Ok((super::store::get_thread(c, &thread_id)?, vec![changed]))
    })
    .await
}

/// Snooze a thread until `until`.
pub async fn snooze(app: &AppHandle, db: &Db, thread_id: String, until: chrono::DateTime<chrono::Utc>) -> AppResult<Thread> {
    write(app, db, move |c| {
        let changed = settle::snooze_sync(c, &thread_id, until, chrono::Utc::now())?;
        Ok((super::store::get_thread(c, &thread_id)?, vec![changed]))
    })
    .await
}

/// Wake a snoozed thread now, or clear the marker of one that woke.
pub async fn wake(app: &AppHandle, db: &Db, thread_id: String) -> AppResult<Thread> {
    write(app, db, move |c| {
        let changed = settle::wake_sync(c, &thread_id, chrono::Utc::now())?;
        Ok((super::store::get_thread(c, &thread_id)?, vec![changed]))
    })
    .await
}

/// Wake every snooze that ran out; returns how many woke.
pub async fn wake_due(app: &AppHandle, db: &Db) -> AppResult<usize> {
    write(app, db, move |c| {
        let changed = settle::wake_due_sync(c, chrono::Utc::now())?;
        Ok((changed.len(), changed))
    })
    .await
}

/// Settle the threads `pick` chooses, read and written in one transaction
/// so no run can start in between. A thread the settle refuses (it became
/// active, archived…) is skipped. Returns the threads settled.
pub async fn auto_settle<F>(app: &AppHandle, db: &Db, pick: F) -> AppResult<Vec<(String, SettleReason)>>
where
    F: FnOnce(&Connection) -> AppResult<Vec<(String, SettleReason)>> + Send + 'static,
{
    write(app, db, move |c| {
        let tx = c.unchecked_transaction()?;
        let now = chrono::Utc::now();
        let mut settled = Vec::new();
        let mut changed = Vec::new();
        for (id, reason) in pick(&*tx)? {
            match settle::settle_thread_sync(&tx, &id, reason, now) {
                Ok(ch) => {
                    changed.push(ch);
                    settled.push((id, reason));
                }
                Err(AppError::Conflict(_) | AppError::Invalid(_)) => {}
                Err(e) => return Err(e),
            }
        }
        tx.commit()?;
        Ok((settled, changed))
    })
    .await
}

/// Something shown with the thread changed outside its lifecycle (PR, CI,
/// preview): tell the UI to refresh it.
pub async fn touched(app: &AppHandle, db: &Db, thread_id: &str) {
    let tid = thread_id.to_string();
    if let Err(e) = write(app, db, move |c| Ok(((), vec![snapshot(c, &tid)?]))).await {
        log::warn!("agents: could not announce a change to {thread_id}: {e}");
    }
}

/// A permission prompt needs the owner: record it and move the run to
/// `needs_you`.
pub async fn ask_permission(
    app: &AppHandle,
    db: &Db,
    run_id: i64,
    request_id: String,
    tool: String,
    input_json: String,
    suggestions_json: Option<String>,
    tool_use_id: Option<String>,
) -> AppResult<()> {
    write(app, db, move |c| Ok(((), ask_sync(c, run_id, &request_id, &tool, &input_json, suggestions_json.as_deref(), tool_use_id.as_deref())?.into_iter().collect()))).await
}

/// Claim a pending prompt with the owner's answer. Returns `(run_id, thread_id)`.
pub async fn claim_permission(db: &Db, request_id: String, allow: bool, message: Option<String>) -> AppResult<(i64, String)> {
    db.call(move |c| claim_sync(c, &request_id, allow, message.as_deref())).await
}

/// The answer could not reach the agent (it stopped meanwhile).
pub async fn expire_permission(db: &Db, request_id: String, message: &'static str) -> AppResult<()> {
    db.call(move |c| permissions::expire_sync(c, &request_id, message)).await
}

/// Once a run has no prompt left waiting, it is working again.
pub async fn settle_permissions(app: &AppHandle, db: &Db, run_id: i64) -> AppResult<()> {
    write(app, db, move |c| Ok(((), settle_sync(c, run_id)?.into_iter().collect()))).await
}

/// Startup: park or fail the runs the app left live, and announce them.
pub fn recover(app: &AppHandle, db: &Db) -> AppResult<usize> {
    let changed = db.with(|c| recover_after_restart(c))?;
    emit(app, &changed);
    Ok(changed.len())
}
