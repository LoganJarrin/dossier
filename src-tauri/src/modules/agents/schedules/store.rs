//! `agents_schedules` (migration `agents_031_scheduled_prompts`): one row per
//! scheduled prompt with its spec as JSON, the next due instant, a deferred
//! run being retried, and the last outcome.

use rusqlite::{params, Connection, OptionalExtension, Row};

use super::model::{ScheduleInput, ScheduleView, Target};
use super::spec::ScheduleSpec;
use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;

pub const SCHEDULES_031: &str = "
CREATE TABLE agents_schedules (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  repo_id INTEGER NOT NULL REFERENCES agents_repos(id) ON DELETE CASCADE,
  prompt TEXT NOT NULL,
  -- schedules::spec::ScheduleSpec as JSON: {\"kind\":\"daily\",\"at\":540}
  spec_json TEXT NOT NULL,
  -- new_thread | continue
  target TEXT NOT NULL DEFAULT 'new_thread',
  model TEXT NOT NULL DEFAULT 'auto',
  permission_mode TEXT NOT NULL DEFAULT 'auto',
  effort TEXT,
  enabled INTEGER NOT NULL DEFAULT 1,
  -- RFC 3339 UTC; NULL while disabled.
  next_run_at TEXT,
  -- A run the inbox deferred: when it was due and when to try again.
  pending_due_at TEXT,
  retry_at TEXT,
  last_run_at TEXT,
  -- started | sent | waiting | skipped | failed
  last_outcome TEXT,
  last_note TEXT,
  last_thread_id TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE INDEX agents_schedules_due ON agents_schedules(enabled, next_run_at);
";

const COLS: &str = "s.id, s.name, s.repo_id, r.name, s.prompt, s.spec_json, s.target, s.model, s.permission_mode, s.effort, s.enabled,
  s.next_run_at, s.pending_due_at, s.last_run_at, s.last_outcome, s.last_note, t.id, t.title, s.retry_at";
const FROM: &str = "FROM agents_schedules s JOIN agents_repos r ON r.id = s.repo_id LEFT JOIN agents_threads t ON t.id = s.last_thread_id";

/// A schedule with what the engine needs beyond the view.
#[derive(Debug, Clone, PartialEq)]
pub struct Stored {
    pub view: ScheduleView,
    pub retry_at: Option<String>,
}

fn from_row(r: &Row) -> rusqlite::Result<Stored> {
    let spec_json: String = r.get(5)?;
    let spec: ScheduleSpec = serde_json::from_str(&spec_json)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e)))?;
    let target: String = r.get(6)?;
    Ok(Stored {
        view: ScheduleView {
            id: r.get(0)?,
            name: r.get(1)?,
            repo_id: r.get(2)?,
            repo_name: r.get(3)?,
            prompt: r.get(4)?,
            spec,
            target: Target::parse(&target),
            model: r.get(7)?,
            permission_mode: r.get(8)?,
            effort: r.get(9)?,
            enabled: r.get(10)?,
            next_run_at: r.get(11)?,
            pending_due_at: r.get(12)?,
            last_run_at: r.get(13)?,
            last_outcome: r.get(14)?,
            last_note: r.get(15)?,
            last_thread_id: r.get(16)?,
            last_thread_title: r.get(17)?,
        },
        retry_at: r.get(18)?,
    })
}

pub fn rows(c: &Connection) -> AppResult<Vec<Stored>> {
    let mut st = c.prepare(&format!("SELECT {COLS} {FROM} ORDER BY s.name COLLATE NOCASE, s.id"))?;
    let rows = st.query_map([], from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn list(c: &Connection) -> AppResult<Vec<ScheduleView>> {
    Ok(rows(c)?.into_iter().map(|r| r.view).collect())
}

pub fn get(c: &Connection, id: i64) -> AppResult<Stored> {
    c.query_row(&format!("SELECT {COLS} {FROM} WHERE s.id = ?1"), [id], from_row)
        .optional()?
        .ok_or_else(|| AppError::not_found("scheduled prompt"))
}

fn spec_json(spec: &ScheduleSpec) -> AppResult<String> {
    serde_json::to_string(spec).map_err(|e| AppError::Internal(format!("schedule spec: {e}")))
}

/// Create or update from Settings; `next_run_at` is computed by the caller.
/// A deferred retry is dropped, since the schedule changed. Returns the id.
pub fn save(c: &Connection, input: &ScheduleInput, next_run_at: Option<&str>) -> AppResult<i64> {
    let spec = spec_json(&input.spec)?;
    let now = now_rfc3339();
    match input.id {
        Some(id) => {
            let n = c.execute(
                "UPDATE agents_schedules SET name = ?2, repo_id = ?3, prompt = ?4, spec_json = ?5, target = ?6, model = ?7,
                   permission_mode = ?8, effort = ?9, enabled = ?10, next_run_at = ?11, pending_due_at = NULL, retry_at = NULL, updated_at = ?12
                 WHERE id = ?1",
                params![id, input.name, input.repo_id, input.prompt, spec, input.target.as_str(), input.model, input.permission_mode, input.effort, input.enabled, next_run_at, now],
            )?;
            if n == 0 {
                return Err(AppError::not_found("scheduled prompt"));
            }
            Ok(id)
        }
        None => {
            c.execute(
                "INSERT INTO agents_schedules(name, repo_id, prompt, spec_json, target, model, permission_mode, effort, enabled, next_run_at, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)",
                params![input.name, input.repo_id, input.prompt, spec, input.target.as_str(), input.model, input.permission_mode, input.effort, input.enabled, next_run_at, now],
            )?;
            Ok(c.last_insert_rowid())
        }
    }
}

pub fn set_enabled(c: &Connection, id: i64, enabled: bool, next_run_at: Option<&str>) -> AppResult<()> {
    let n = c.execute(
        "UPDATE agents_schedules SET enabled = ?2, next_run_at = ?3, pending_due_at = NULL, retry_at = NULL, updated_at = ?4 WHERE id = ?1",
        params![id, enabled, next_run_at, now_rfc3339()],
    )?;
    if n == 0 {
        return Err(AppError::not_found("scheduled prompt"));
    }
    Ok(())
}

pub fn delete(c: &Connection, id: i64) -> AppResult<()> {
    c.execute("DELETE FROM agents_schedules WHERE id = ?1", [id])?;
    Ok(())
}

/// Move the schedule on to its next due time (before a run is delivered, so
/// a crash cannot run it twice).
pub fn set_next(c: &Connection, id: i64, next_run_at: &str) -> AppResult<()> {
    c.execute("UPDATE agents_schedules SET next_run_at = ?2 WHERE id = ?1", params![id, next_run_at])?;
    Ok(())
}

/// A deferred run: remember when it was due and when to try again.
pub fn set_pending(c: &Connection, id: i64, due: Option<&str>, retry_at: Option<&str>) -> AppResult<()> {
    c.execute("UPDATE agents_schedules SET pending_due_at = ?2, retry_at = ?3 WHERE id = ?1", params![id, due, retry_at])?;
    Ok(())
}

/// What a run (or a skip) came to. `ran` also stamps `last_run_at` and the
/// thread; a skip or failure keeps the previous thread link.
pub struct Outcome<'a> {
    pub outcome: &'a str,
    pub note: Option<&'a str>,
    pub thread_id: Option<&'a str>,
    pub ran: bool,
}

pub fn record(c: &Connection, id: i64, o: &Outcome<'_>) -> AppResult<()> {
    if o.ran {
        c.execute(
            "UPDATE agents_schedules SET last_outcome = ?2, last_note = ?3, last_run_at = ?4, last_thread_id = COALESCE(?5, last_thread_id) WHERE id = ?1",
            params![id, o.outcome, o.note, now_rfc3339(), o.thread_id],
        )?;
    } else {
        c.execute("UPDATE agents_schedules SET last_outcome = ?2, last_note = ?3 WHERE id = ?1", params![id, o.outcome, o.note])?;
    }
    Ok(())
}
