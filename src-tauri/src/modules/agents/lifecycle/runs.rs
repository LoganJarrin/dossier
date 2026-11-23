//! Run writes (queue, transition, pause, requeue, cancel, restart recovery),
//! why a run is paused, and what prompt a run starts with.

use rusqlite::{params, Connection, OptionalExtension};

use super::{permissions, snapshot, ThreadUpdated};
use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;
use crate::modules::agents::state::{RunState, LIVE_SQL, PENDING_SQL};
use crate::modules::agents::store;
use crate::modules::agents::usage::RESUME_PROMPT;
use crate::modules::agents::usage_store::now_epoch;

/// A run interrupted by an app restart (an update, a quit) resumes its session
/// this many times; after that it is marked failed so a crash loop can't spin.
pub const MAX_RESTART_RESUMES: i64 = 3;
/// Seconds after launch before an interrupted run resumes.
const RESTART_RESUME_DELAY: i64 = 15;
const RESTART_NOTE: &str = "interrupted when Dossier restarted; resuming";
const RESTART_FAILED: &str = "app closed during run";
/// The nudge for a run a restart cut off. Unlike a usage pause, the turn
/// stopped mid-way, so a command may have run without the agent seeing it finish.
pub const RESTART_RESUME_PROMPT: &str = "Dossier restarted in the middle of your last turn, so it was cut short. \
Before you repeat a command that changes state, such as a push, a migration, a deploy or a write to a file outside \
the worktree, check that it didn't already take effect. Then continue where you left off.";

/// The prompt to send when launching `run_id`, and whether it is a resume.
/// A resumed run gets the nudge for its last pause plus anything appended
/// since it last ran; a fresh run gets its whole prompt. Records what was
/// handed over.
pub fn launch_prompt(c: &Connection, run_id: i64, session_started: bool) -> AppResult<(String, bool)> {
    let (prompt, pauses, delivered, reason): (String, i64, Option<i64>, Option<String>) = c.query_row(
        "SELECT prompt, pauses, prompt_delivered, pause_reason FROM agents_runs WHERE id = ?1",
        [run_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let resume = pauses > 0 && session_started;
    let nudge = resume_nudge(PauseReason::from_db(reason.as_deref()));
    let text = if resume { resume_text(nudge, &prompt, delivered) } else { prompt.clone() };
    c.execute("UPDATE agents_runs SET prompt_delivered = ?2 WHERE id = ?1", params![run_id, prompt.len() as i64])?;
    Ok((text, resume))
}

pub(super) fn resume_nudge(reason: PauseReason) -> &'static str {
    match reason {
        PauseReason::Usage => RESUME_PROMPT,
        PauseReason::Restart => RESTART_RESUME_PROMPT,
    }
}

pub(super) fn resume_text(nudge: &str, prompt: &str, delivered: Option<i64>) -> String {
    let from = delivered.map_or(prompt.len(), |d| (d.max(0) as usize).min(prompt.len()));
    let added = prompt.get(from..).unwrap_or("").trim_start_matches(['\n', '-', ' ']).trim();
    if added.is_empty() {
        nudge.to_string()
    } else {
        format!("{nudge}\n\nWhile you were paused, this arrived:\n\n{added}")
    }
}

/// Why a run is paused (`agents_runs.pause_reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseReason {
    /// A Claude usage limit; resumes after the reset when auto-resume is on.
    Usage,
    /// Dossier restarted mid-run; always resumes shortly after launch.
    Restart,
}

impl PauseReason {
    pub fn as_str(self) -> &'static str {
        match self {
            PauseReason::Usage => "usage",
            PauseReason::Restart => "restart",
        }
    }

    /// Rows from before the column existed read as a usage pause.
    fn from_db(s: Option<&str>) -> PauseReason {
        if s == Some(PauseReason::Restart.as_str()) { PauseReason::Restart } else { PauseReason::Usage }
    }
}

/// The reason the thread's paused run is paused, if it has one.
pub fn paused_reason(c: &Connection, thread_id: &str) -> AppResult<Option<PauseReason>> {
    let r: Option<Option<String>> = c
        .query_row(
            "SELECT pause_reason FROM agents_runs WHERE thread_id = ?1 AND state = ?2 ORDER BY id DESC LIMIT 1",
            params![thread_id, RunState::PausedLimit.as_str()],
            |r| r.get(0),
        )
        .optional()?;
    Ok(r.map(|r| PauseReason::from_db(r.as_deref())))
}

fn run_state(c: &Connection, run_id: i64) -> AppResult<(RunState, String)> {
    let (cur, thread_id): (String, String) = c
        .query_row("SELECT state, thread_id FROM agents_runs WHERE id = ?1", [run_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
        .ok_or_else(|| AppError::not_found("run"))?;
    let cur: RunState = cur.parse().map_err(|_| AppError::Internal(format!("bad run state {cur}")))?;
    Ok((cur, thread_id))
}

fn set_thread_state(c: &Connection, thread_id: &str, state: RunState, now: &str) -> AppResult<()> {
    c.execute("UPDATE agents_threads SET state = ?2, updated_at = ?3 WHERE id = ?1", params![thread_id, state.as_str(), now])?;
    Ok(())
}

/// Queue a run; the routed model and its reason are recorded on the run.
#[cfg(test)]
pub fn queue_run(c: &Connection, thread_id: &str, prompt: &str) -> AppResult<ThreadUpdated> {
    queue_run_with(c, thread_id, prompt, &[])
}

/// Queue a run carrying worktree-relative image attachments. A `/clear`
/// waiting on the thread (`new_session_next`) moves onto this run, and a
/// settled thread reopens.
pub fn queue_run_with(c: &Connection, thread_id: &str, prompt: &str, images: &[String]) -> AppResult<ThreadUpdated> {
    let route = store::route_for(c, thread_id, prompt)?;
    c.execute(
        "INSERT INTO agents_runs(thread_id, prompt, state, model, model_reason, images_json, new_session)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, (SELECT new_session_next FROM agents_threads WHERE id = ?1))",
        params![thread_id, prompt, RunState::Queued.as_str(), route.model, route.reason, serde_json::to_string(images)?],
    )?;
    let run_id = c.last_insert_rowid();
    c.execute("UPDATE agents_threads SET new_session_next = 0 WHERE id = ?1 AND new_session_next <> 0", [thread_id])?;
    super::settle::reopen_on_run(c, thread_id)?;
    set_thread_state(c, thread_id, RunState::Queued, &now_rfc3339())?;
    Ok(ThreadUpdated::moved(thread_id, run_id, RunState::Queued))
}

/// Move a run (and its thread) to `next` if the state machine allows it.
/// None when the transition was illegal (e.g. already cancelled).
pub fn transition_sync(c: &Connection, run_id: i64, next: RunState, error: Option<&str>) -> AppResult<Option<ThreadUpdated>> {
    let (cur, thread_id) = run_state(c, run_id)?;
    if cur == next {
        return Ok(Some(ThreadUpdated::moved(&thread_id, run_id, next)));
    }
    if !cur.can_go(next) {
        return Ok(None);
    }
    let now = now_rfc3339();
    let started = if next == RunState::Starting { Some(now.clone()) } else { None };
    let ended = if next.is_terminal() { Some(now.clone()) } else { None };
    c.execute(
        "UPDATE agents_runs SET state = ?2, started_at = COALESCE(?3, started_at),
           ended_at = COALESCE(?4, ended_at), error = COALESCE(?5, error) WHERE id = ?1",
        params![run_id, next.as_str(), started, ended, error],
    )?;
    set_thread_state(c, &thread_id, next, &now)?;
    if !next.is_live() {
        permissions::expire_for_run(c, run_id, &now)?;
    }
    Ok(Some(ThreadUpdated::moved(&thread_id, run_id, next)))
}

/// How a run is paused.
pub struct Pause<'a> {
    pub reason: PauseReason,
    /// Unix seconds.
    pub resume_at: i64,
    /// Shown on the run as its error line.
    pub note: &'a str,
}

/// Pause a live run: the counters and the state change land together, or
/// not at all when the run can no longer pause. A usage pause also clears
/// "Run anyway", so the resumed run waits for the guard again.
pub fn pause_sync(c: &Connection, run_id: i64, pause: &Pause) -> AppResult<Option<ThreadUpdated>> {
    let (cur, _) = run_state(c, run_id)?;
    if !cur.can_go(RunState::PausedLimit) {
        return Ok(None);
    }
    let tx = c.unchecked_transaction()?;
    tx.execute(
        "UPDATE agents_runs SET resume_at = ?2, pauses = pauses + 1, pause_reason = ?3,
           usage_override = CASE WHEN ?4 = 1 THEN 0 ELSE usage_override END WHERE id = ?1",
        params![run_id, pause.resume_at, pause.reason.as_str(), (pause.reason == PauseReason::Usage) as i64],
    )?;
    let out = transition_sync(&tx, run_id, RunState::PausedLimit, Some(pause.note))?;
    tx.commit()?;
    Ok(out)
}

/// Move a paused run back to the queue, clearing what the pause set except
/// `pause_reason`, which `launch_prompt` reads to pick the nudge. Readers of
/// "why is it paused" also check the state, so a queued run's reason is inert.
pub fn requeue_sync(c: &Connection, run_id: i64) -> AppResult<Option<ThreadUpdated>> {
    let tx = c.unchecked_transaction()?;
    let n = tx.execute(
        "UPDATE agents_runs SET error = NULL, resume_at = NULL WHERE id = ?1 AND state = ?2",
        params![run_id, RunState::PausedLimit.as_str()],
    )?;
    if n == 0 {
        return Ok(None);
    }
    let out = transition_sync(&tx, run_id, RunState::Queued, None)?;
    tx.commit()?;
    Ok(out)
}

/// "Run anyway": let the thread's run waiting on the usage guard (paused
/// first, then queued) past it, requeueing a paused one.
pub fn run_anyway_sync(c: &Connection, thread_id: &str) -> AppResult<(i64, Option<ThreadUpdated>)> {
    let (run_id, state) = waiting_run(c, thread_id)?.ok_or_else(|| AppError::invalid("nothing on this thread is waiting for usage"))?;
    c.execute("UPDATE agents_runs SET usage_override = 1 WHERE id = ?1", [run_id])?;
    let moved = if state == RunState::PausedLimit { requeue_sync(c, run_id)? } else { None };
    Ok((run_id, moved))
}

/// The thread's run that is waiting on the usage guard: paused first, then queued.
pub(super) fn waiting_run(c: &Connection, thread_id: &str) -> AppResult<Option<(i64, RunState)>> {
    let row: Option<(i64, String)> = c
        .query_row(
            "SELECT id, state FROM agents_runs WHERE thread_id = ?1 AND state IN (?2, ?3)
             ORDER BY CASE state WHEN ?2 THEN 0 ELSE 1 END, id LIMIT 1",
            params![thread_id, RunState::PausedLimit.as_str(), RunState::Queued.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(row.and_then(|(id, s)| s.parse().ok().map(|s| (id, s))))
}

/// Cancel the thread's oldest run that has not started (queued or paused).
pub fn cancel_pending_sync(c: &Connection, thread_id: &str) -> AppResult<Option<ThreadUpdated>> {
    let run_id: Option<i64> = c
        .query_row(
            &format!("SELECT id FROM agents_runs WHERE thread_id = ?1 AND state IN ({PENDING_SQL}) ORDER BY id LIMIT 1"),
            [thread_id],
            |r| r.get(0),
        )
        .optional()?;
    let run_id = run_id.ok_or_else(|| AppError::invalid("nothing is running on this thread"))?;
    transition_sync(c, run_id, RunState::Cancelled, Some("cancelled before start"))
}

/// A queued run that never started, on `thread_id`; the error says why not.
fn unstarted(c: &Connection, thread_id: &str, run_id: i64) -> AppResult<()> {
    let row: Option<(String, Option<String>)> = c
        .query_row("SELECT state, started_at FROM agents_runs WHERE id = ?1 AND thread_id = ?2", params![run_id, thread_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    match row {
        None => Err(AppError::not_found("queued run")),
        Some((state, None)) if state == RunState::Queued.as_str() => Ok(()),
        Some(_) => Err(AppError::Conflict("that run has already started, so it can't be changed".into())),
    }
}

/// Replace the prompt of a queued run that never started. A resumed run is
/// left alone: what it was already given is tracked by byte offset.
pub fn edit_queued_sync(c: &Connection, thread_id: &str, run_id: i64, prompt: &str) -> AppResult<ThreadUpdated> {
    unstarted(c, thread_id, run_id)?;
    c.execute(
        "UPDATE agents_runs SET prompt = ?2 WHERE id = ?1 AND state = ?3 AND started_at IS NULL AND prompt_delivered IS NULL",
        params![run_id, prompt, RunState::Queued.as_str()],
    )?;
    snapshot(c, thread_id)
}

/// Remove a queued run that never started from the queue (it is cancelled).
pub fn cancel_queued_sync(c: &Connection, thread_id: &str, run_id: i64) -> AppResult<Option<ThreadUpdated>> {
    unstarted(c, thread_id, run_id)?;
    transition_sync(c, run_id, RunState::Cancelled, Some("removed from the queue"))
}

/// Add `text` to a run still waiting in the queue; None when it left the
/// queue meanwhile.
pub fn append_to_queued(c: &Connection, run_id: i64, text: &str) -> AppResult<Option<ThreadUpdated>> {
    let n = c.execute(
        "UPDATE agents_runs SET prompt = prompt || ?2 WHERE id = ?1 AND state = ?3",
        params![run_id, format!("\n\n---\n\n{text}"), RunState::Queued.as_str()],
    )?;
    if n == 0 {
        return Ok(None);
    }
    let (_, thread_id) = run_state(c, run_id)?;
    snapshot(c, &thread_id).map(Some)
}

/// Runs the app left live when it last closed: queued runs simply stay
/// queued; live ones pause and resume on their own session shortly after
/// launch, unless they were already resumed too often, in which case they
/// fail. Prompts nobody answered are denied.
pub fn recover_after_restart(c: &Connection) -> AppResult<Vec<ThreadUpdated>> {
    permissions::deny_all_pending(c, "app closed")?;
    let live: Vec<(i64, i64)> = {
        let mut st = c.prepare(&format!("SELECT id, pauses FROM agents_runs WHERE state IN ({LIVE_SQL}) ORDER BY id"))?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        rows
    };
    let resume_at = now_epoch() + RESTART_RESUME_DELAY;
    let mut out = Vec::new();
    for (run_id, pauses) in live {
        let moved = if pauses < MAX_RESTART_RESUMES {
            pause_sync(c, run_id, &Pause { reason: PauseReason::Restart, resume_at, note: RESTART_NOTE })?
        } else {
            transition_sync(c, run_id, RunState::Failed, Some(RESTART_FAILED))?
        };
        out.extend(moved);
    }
    // A thread left showing a live state without a live run follows its newest run.
    c.execute(
        &format!(
            "UPDATE agents_threads SET state = COALESCE(
               (SELECT r.state FROM agents_runs r WHERE r.thread_id = agents_threads.id ORDER BY r.id DESC LIMIT 1), ?2),
               updated_at = ?1
             WHERE state IN ({LIVE_SQL})"
        ),
        params![now_rfc3339(), RunState::Failed.as_str()],
    )?;
    Ok(out)
}
