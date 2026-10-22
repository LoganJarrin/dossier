//! `agents_help_requests` reads and writes. Status changes are guarded by the
//! expected current status, so a double click or a race changes nothing.

use chrono::{Duration, SecondsFormat, Utc};
use rusqlite::{params, Connection, OptionalExtension};

use super::model::{help_from_row, HelpRequest, NewRequest, Status, HELP_SELECT};
use super::policy;
use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;

/// What happened to a submitted request.
#[derive(Debug, Clone, PartialEq)]
pub enum Inserted {
    New(i64),
    /// Same as a request still open on the thread.
    Merged(i64),
    /// Refused by a rate limit, with the sentence for the agent.
    Limited(String),
}

fn open_list() -> String {
    Status::OPEN.iter().map(|s| format!("'{s}'")).collect::<Vec<_>>().join(",")
}

/// Insert a validated request, merging duplicates and applying the limits.
pub fn insert(c: &Connection, thread_id: &str, run_id: i64, r: &NewRequest, auto: bool) -> AppResult<Inserted> {
    let key = policy::dedupe_key(r);
    let open = open_list();
    let dup: Option<i64> = c
        .query_row(
            &format!("SELECT id FROM agents_help_requests WHERE thread_id = ?1 AND dedupe_key = ?2 AND status IN ({open}) ORDER BY id LIMIT 1"),
            params![thread_id, key],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = dup {
        return Ok(Inserted::Merged(id));
    }
    let open_on_thread: i64 = c.query_row(
        &format!("SELECT COUNT(*) FROM agents_help_requests WHERE thread_id = ?1 AND status IN ({open})"),
        [thread_id],
        |row| row.get(0),
    )?;
    let hour_ago = (Utc::now() - Duration::hours(1)).to_rfc3339_opts(SecondsFormat::Millis, true);
    let last_hour: i64 = c.query_row("SELECT COUNT(*) FROM agents_help_requests WHERE created_at >= ?1", [&hour_ago], |row| row.get(0))?;
    if let Some(why) = policy::limit_reason(open_on_thread, last_hour) {
        return Ok(Inserted::Limited(why));
    }
    let now = now_rfc3339();
    let (st, decided) = if auto { (Status::Approved, Some(now.clone())) } else { (Status::Pending, None) };
    c.execute(
        "INSERT INTO agents_help_requests(thread_id, run_id, action, reason, details, params_json, dedupe_key, status, auto_approved, created_at, decided_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![thread_id, run_id, r.action, r.reason, r.details, r.params.to_string(), key, st, auto as i64, now, decided],
    )?;
    Ok(Inserted::New(c.last_insert_rowid()))
}

pub fn get(c: &Connection, id: i64) -> AppResult<HelpRequest> {
    c.query_row(&format!("{HELP_SELECT} WHERE h.id = ?1"), [id], help_from_row)
        .optional()?
        .ok_or_else(|| AppError::not_found(format!("help request #{id}")))
}

/// A thread's requests, newest first.
pub fn list_for_thread(c: &Connection, thread_id: &str) -> AppResult<Vec<HelpRequest>> {
    let mut st = c.prepare(&format!("{HELP_SELECT} WHERE h.thread_id = ?1 ORDER BY h.id DESC LIMIT 50"))?;
    let rows = st.query_map([thread_id], help_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Requests waiting for the owner on unarchived threads, oldest first.
pub fn list_pending(c: &Connection) -> AppResult<Vec<HelpRequest>> {
    let mut st = c.prepare(&format!("{HELP_SELECT} WHERE h.status = 'pending' AND t.archived = 0 ORDER BY h.id LIMIT 100"))?;
    let rows = st.query_map([], help_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn pending_count(c: &Connection) -> AppResult<i64> {
    Ok(c.query_row(
        "SELECT COUNT(*) FROM agents_help_requests h JOIN agents_threads t ON t.id = h.thread_id WHERE h.status = 'pending' AND t.archived = 0",
        [],
        |r| r.get(0),
    )?)
}

/// Move `from` → `to`, recording the owner's note when given. False when the
/// request was not in `from` any more.
pub fn transition(c: &Connection, id: i64, from: Status, to: Status, note: Option<&str>) -> AppResult<bool> {
    let now = now_rfc3339();
    let finished = to.is_finished().then(|| now.clone());
    let decided = (from == Status::Pending).then(|| now.clone());
    let n = c.execute(
        "UPDATE agents_help_requests SET status = ?3, note = COALESCE(?4, note),
           decided_at = COALESCE(?5, decided_at), finished_at = COALESCE(?6, finished_at)
         WHERE id = ?1 AND status = ?2",
        params![id, from, to, note, decided, finished],
    )?;
    Ok(n == 1)
}

/// Record the outcome of a running request.
pub fn finish(c: &Connection, id: i64, ok: bool, result: &str) -> AppResult<bool> {
    let to = if ok { Status::Done } else { Status::Failed };
    let n = c.execute(
        "UPDATE agents_help_requests SET status = ?2, result = ?3, finished_at = ?4 WHERE id = ?1 AND status = 'running'",
        params![id, to, result, now_rfc3339()],
    )?;
    Ok(n == 1)
}

pub fn mark_delivered(c: &Connection, id: i64) -> AppResult<()> {
    c.execute("UPDATE agents_help_requests SET delivered_at = ?2 WHERE id = ?1 AND delivered_at IS NULL", params![id, now_rfc3339()])?;
    Ok(())
}

/// Finished requests whose outcome has not reached their thread yet.
pub fn undelivered(c: &Connection) -> AppResult<Vec<i64>> {
    let finished = Status::FINISHED.iter().map(|s| format!("'{s}'")).collect::<Vec<_>>().join(",");
    let mut st = c.prepare(&format!(
        "SELECT id FROM agents_help_requests WHERE delivered_at IS NULL AND status IN ({finished}) ORDER BY id LIMIT 50"
    ))?;
    let rows = st.query_map([], |r| r.get(0))?.collect::<Result<Vec<i64>, _>>()?;
    Ok(rows)
}

/// After a restart: requests that were running are failed (their process is
/// gone); approved ones are returned so they can run now.
pub fn recover(c: &Connection) -> AppResult<Vec<i64>> {
    c.execute(
        "UPDATE agents_help_requests SET status = 'failed', finished_at = ?1,
           result = 'Dossier closed before this finished. Ask again if you still need it.'
         WHERE status = 'running'",
        [now_rfc3339()],
    )?;
    let mut st = c.prepare("SELECT id FROM agents_help_requests WHERE status = 'approved' ORDER BY id")?;
    let rows = st.query_map([], |r| r.get(0))?.collect::<Result<Vec<i64>, _>>()?;
    Ok(rows)
}

/// Requests of a thread that is archived and that have not started (pending
/// or approved) are declined quietly; running ones finish as usual.
pub fn decline_for_thread(c: &Connection, thread_id: &str, why: &str) -> AppResult<usize> {
    Ok(c.execute(
        "UPDATE agents_help_requests SET status = 'declined', note = ?2, decided_at = COALESCE(decided_at, ?3), finished_at = ?3, delivered_at = ?3
         WHERE thread_id = ?1 AND status IN ('pending', 'approved')",
        params![thread_id, why, now_rfc3339()],
    )?)
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
