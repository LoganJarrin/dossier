//! The database side of "Rewind to before this run" (see agents/rewind.rs):
//! marking the rewound runs, starting the next run on a fresh Claude session,
//! and putting both back on undo.

use rusqlite::{params, Connection, OptionalExtension};

use super::{snapshot, ThreadUpdated};
use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;
use crate::modules::agents::queries::{active_runs, Scope};

/// One rewind about to be recorded.
#[derive(Debug, Clone, Default)]
pub struct NewRewind {
    pub thread_id: String,
    /// The run the thread goes back to before; it and every later run are rewound.
    pub run_id: i64,
    /// The thread's newest run when the rewind was checked.
    pub last_run_id: i64,
    pub files: bool,
    pub target_sha: Option<String>,
    pub undo_sha: Option<String>,
    pub undo_ref: Option<String>,
}

/// A rewind row as undo needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct RewindRow {
    pub id: i64,
    pub thread_id: String,
    pub run_id: i64,
    pub last_run_id: i64,
    pub files: bool,
    pub target_sha: Option<String>,
    pub undo_sha: Option<String>,
    pub undo_ref: Option<String>,
    pub created_at: String,
    pub undone_at: Option<String>,
}

const ROW_COLS: &str = "id, thread_id, run_id, last_run_id, files, target_sha, undo_sha, undo_ref, created_at, undone_at";

fn row(r: &rusqlite::Row) -> rusqlite::Result<RewindRow> {
    Ok(RewindRow {
        id: r.get(0)?,
        thread_id: r.get(1)?,
        run_id: r.get(2)?,
        last_run_id: r.get(3)?,
        files: r.get::<_, i64>(4)? != 0,
        target_sha: r.get(5)?,
        undo_sha: r.get(6)?,
        undo_ref: r.get(7)?,
        created_at: r.get(8)?,
        undone_at: r.get(9)?,
    })
}

/// The thread's newest run id, 0 when it has none.
pub fn last_run_id(c: &Connection, thread_id: &str) -> AppResult<i64> {
    Ok(c.query_row("SELECT COALESCE(MAX(id), 0) FROM agents_runs WHERE thread_id = ?1", [thread_id], |r| r.get(0))?)
}

/// The thread's newest rewind, undone or not.
pub fn latest_rewind(c: &Connection, thread_id: &str) -> AppResult<Option<RewindRow>> {
    let sql = format!("SELECT {ROW_COLS} FROM agents_rewinds WHERE thread_id = ?1 ORDER BY id DESC LIMIT 1");
    Ok(c.query_row(&sql, [thread_id], row).optional()?)
}

/// The newest rewind while it can still be undone: not undone yet and no
/// run queued on the thread since.
pub fn undoable(c: &Connection, thread_id: &str) -> AppResult<Option<RewindRow>> {
    let Some(r) = latest_rewind(c, thread_id)? else { return Ok(None) };
    if r.undone_at.is_some() || last_run_id(c, thread_id)? != r.last_run_id {
        return Ok(None);
    }
    Ok(Some(r))
}

/// Record the rewind: the run and every later one are marked rewound and
/// the thread's next run starts a new Claude session. Refused when a run
/// was queued since the rewind was checked.
pub fn rewind_sync(c: &Connection, r: &NewRewind) -> AppResult<(i64, ThreadUpdated)> {
    let tx = c.unchecked_transaction()?;
    if active_runs(&tx, Scope::Thread(&r.thread_id))? > 0 || last_run_id(&tx, &r.thread_id)? != r.last_run_id {
        return Err(AppError::Conflict("a run started on this thread meanwhile; nothing was rewound".into()));
    }
    let prev: i64 = tx.query_row("SELECT new_session_next FROM agents_threads WHERE id = ?1", params![r.thread_id], |x| x.get(0))?;
    let now = now_rfc3339();
    tx.execute(
        "INSERT INTO agents_rewinds(thread_id, run_id, last_run_id, files, target_sha, undo_sha, undo_ref, prev_new_session, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![r.thread_id, r.run_id, r.last_run_id, r.files as i64, r.target_sha, r.undo_sha, r.undo_ref, prev, now],
    )?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "UPDATE agents_runs SET rewound_at = ?3, rewind_id = ?4 WHERE thread_id = ?1 AND id >= ?2 AND rewound_at IS NULL",
        params![r.thread_id, r.run_id, now, id],
    )?;
    tx.execute("UPDATE agents_threads SET new_session_next = 1, updated_at = ?2 WHERE id = ?1", params![r.thread_id, now])?;
    let out = snapshot(&tx, &r.thread_id)?;
    tx.commit()?;
    Ok((id, out))
}

/// Put a rewind's conversation side back: its runs lose the mark and the
/// thread's `/clear` flag returns to what it was.
pub fn undo_rewind_sync(c: &Connection, rewind_id: i64) -> AppResult<ThreadUpdated> {
    let tx = c.unchecked_transaction()?;
    let (thread_id, prev): (String, i64) = tx
        .query_row("SELECT thread_id, prev_new_session FROM agents_rewinds WHERE id = ?1 AND undone_at IS NULL", [rewind_id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?
        .ok_or_else(|| AppError::Conflict("that rewind was already undone".into()))?;
    if undoable(&tx, &thread_id)?.map(|r| r.id) != Some(rewind_id) {
        return Err(AppError::Conflict("a run started after the rewind, so it can no longer be undone".into()));
    }
    let now = now_rfc3339();
    tx.execute("UPDATE agents_rewinds SET undone_at = ?2 WHERE id = ?1", params![rewind_id, now])?;
    tx.execute("UPDATE agents_runs SET rewound_at = NULL, rewind_id = NULL WHERE rewind_id = ?1", [rewind_id])?;
    tx.execute("UPDATE agents_threads SET new_session_next = ?2, updated_at = ?3 WHERE id = ?1", params![thread_id, prev, now])?;
    let out = snapshot(&tx, &thread_id)?;
    tx.commit()?;
    Ok(out)
}
