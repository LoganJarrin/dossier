//! Thread writes: a new thread with its first run, follow-ups queued as new
//! runs, archiving.

use rusqlite::{params, Connection};

use super::runs::{paused_reason, queue_run_with, PauseReason};
use crate::modules::agents::queries::{active_runs, ensure_inactive, Scope};
use super::{snapshot, ThreadUpdated};
use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;
use crate::modules::agents::merge_store;
use crate::modules::agents::model::Thread;
use crate::modules::agents::routing::ModelChoice;
use crate::modules::agents::state::RunState;
use crate::modules::agents::store;

/// A thread row, validated by the caller (worktree made, model checked).
pub struct NewThread {
    pub id: String,
    pub repo_id: i64,
    pub title: String,
    pub branch: String,
    pub worktree_path: String,
    pub base_ref: String,
    pub session_id: String,
    pub model: ModelChoice,
    pub permission_mode: String,
    /// `thread_title::SOURCE_*`: 'user' when the caller named the thread.
    pub title_source: &'static str,
    /// `--effort` for its runs; None is the CLI default.
    pub effort: Option<String>,
    /// Worktree-relative image attachments for the first run.
    pub images: Vec<String>,
    /// Where a fork or side chat came from; default for a plain thread.
    pub lineage: Lineage,
}

/// A fork's or side chat's origin (columns from `agents_027_forks`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lineage {
    pub forked_from_thread_id: Option<String>,
    pub forked_from_run_id: Option<i64>,
    pub side_of_thread_id: Option<String>,
    /// The Claude session the first launch forks with `--fork-session`.
    pub fork_session_id: Option<String>,
}

/// Insert the thread and queue its first run (with `t.images`).
pub fn create_sync(c: &Connection, t: &NewThread, prompt: &str) -> AppResult<(Thread, ThreadUpdated)> {
    c.execute(
        "INSERT INTO agents_threads(id, repo_id, title, branch, worktree_path, base_ref, session_id, model, permission_mode, state, title_source, effort,
           forked_from_thread_id, forked_from_run_id, side_of_thread_id, fork_session_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        params![
            t.id, t.repo_id, t.title, t.branch, t.worktree_path, t.base_ref, t.session_id, t.model, t.permission_mode, RunState::Queued.as_str(), t.title_source, t.effort,
            t.lineage.forked_from_thread_id, t.lineage.forked_from_run_id, t.lineage.side_of_thread_id, t.lineage.fork_session_id
        ],
    )?;
    let changed = queue_run_with(c, &t.id, prompt, &t.images)?;
    Ok((store::get_thread(c, &t.id)?, changed))
}

/// Queue a follow-up as a new run that resumes the session. Refuses while the
/// thread already has a run waiting or paused.
pub fn queue_follow_up_sync(c: &Connection, thread_id: &str, prompt: &str, images: &[String]) -> AppResult<(Thread, ThreadUpdated)> {
    match paused_reason(c, thread_id)? {
        Some(PauseReason::Restart) => {
            return Err(AppError::Conflict("this thread is resuming after Dossier restarted; send this once it is running".into()))
        }
        Some(PauseReason::Usage) => {
            return Err(AppError::Conflict(
                "this thread is paused by a usage limit; it resumes on its own, or choose Run anyway".into(),
            ))
        }
        None => {}
    }
    if active_runs(c, Scope::Thread(thread_id))? > 0 {
        return Err(AppError::Conflict("this thread already has a run waiting to start".into()));
    }
    let changed = queue_run_with(c, thread_id, prompt, images)?;
    Ok((store::get_thread(c, thread_id)?, changed))
}

/// `/clear`: the thread's next run starts a new Claude session. A queued run
/// that never started takes it now; otherwise the thread keeps it for the
/// next run queued (a live run keeps its session to the end).
pub fn clear_session_sync(c: &Connection, thread_id: &str) -> AppResult<ThreadUpdated> {
    let tx = c.unchecked_transaction()?;
    let n = tx.execute(
        "UPDATE agents_runs SET new_session = 1 WHERE id = (
           SELECT id FROM agents_runs WHERE thread_id = ?1 AND state = ?2 AND started_at IS NULL ORDER BY id DESC LIMIT 1)",
        params![thread_id, RunState::Queued.as_str()],
    )?;
    if n == 0 {
        let n = tx.execute("UPDATE agents_threads SET new_session_next = 1 WHERE id = ?1", [thread_id])?;
        if n == 0 {
            return Err(AppError::not_found("thread"));
        }
    }
    let out = snapshot(&tx, thread_id)?;
    tx.commit()?;
    Ok(out)
}

fn write_archived(c: &Connection, thread_id: &str, archived: bool) -> AppResult<ThreadUpdated> {
    let n = c.execute(
        "UPDATE agents_threads SET archived = ?2, updated_at = ?3 WHERE id = ?1",
        params![thread_id, archived as i64, now_rfc3339()],
    )?;
    if n == 0 {
        return Err(AppError::not_found("thread"));
    }
    snapshot(c, thread_id)
}

/// Archive (refused while a run waits to start) or unarchive a thread.
pub fn set_archived_sync(c: &Connection, thread_id: &str, archived: bool) -> AppResult<ThreadUpdated> {
    if archived {
        ensure_inactive(c, Scope::Thread(thread_id), "stop or cancel the thread's waiting run before archiving")?;
    }
    write_archived(c, thread_id, archived)
}

/// Mark the PR merged and archive the thread in one go. Merged is final: a
/// CI poll that read "open" a moment earlier can't undo it.
pub fn merged_sync(c: &Connection, thread_id: &str) -> AppResult<ThreadUpdated> {
    let tx = c.unchecked_transaction()?;
    merge_store::set_merged(&tx, thread_id)?;
    let out = write_archived(&tx, thread_id, true)?;
    tx.commit()?;
    Ok(out)
}
