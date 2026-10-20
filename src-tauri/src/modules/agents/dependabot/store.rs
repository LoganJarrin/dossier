//! Database access for the Dependabot check: runs and the last successful run.

use rusqlite::{params, Connection, OptionalExtension, Row};

use super::model::{RunSummary, RunView};
use crate::core::error::AppResult;

/// Runs kept; older ones are pruned after each insert.
const KEEP_RUNS: i64 = 30;

/// A finished run, ready to insert.
pub struct NewRun<'a> {
    pub started_at: &'a str,
    pub finished_at: &'a str,
    pub status: &'a str,
    pub trigger: &'a str,
    pub error: Option<&'a str>,
    pub summary: &'a RunSummary,
}

const RUN_COLS: &str = "id, started_at, finished_at, status, trigger, error, prs, alerts, summary_json";

fn run_from_row(r: &Row) -> rusqlite::Result<RunView> {
    let json: String = r.get(8)?;
    Ok(RunView {
        id: r.get(0)?,
        started_at: r.get(1)?,
        finished_at: r.get(2)?,
        status: r.get(3)?,
        trigger: r.get(4)?,
        error: r.get(5)?,
        prs: r.get(6)?,
        alerts: r.get(7)?,
        summary: serde_json::from_str(&json).unwrap_or_default(),
    })
}

pub fn insert_run(c: &Connection, run: &NewRun) -> AppResult<i64> {
    let prs: usize = run.summary.repos.iter().map(|r| r.prs.len()).sum();
    let alerts: usize = run.summary.repos.iter().map(|r| r.alerts.len()).sum();
    c.execute(
        "INSERT INTO agents_dependabot_runs(started_at, finished_at, status, trigger, error, prs, alerts, summary_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            run.started_at,
            run.finished_at,
            run.status,
            run.trigger,
            run.error,
            prs as i64,
            alerts as i64,
            serde_json::to_string(run.summary)?
        ],
    )?;
    let id = c.last_insert_rowid();
    c.execute(
        "DELETE FROM agents_dependabot_runs WHERE id NOT IN (SELECT id FROM agents_dependabot_runs ORDER BY id DESC LIMIT ?1)",
        [KEEP_RUNS],
    )?;
    Ok(id)
}

/// The newest run with `status`, or of any status when None.
pub fn latest_run(c: &Connection, status: Option<&str>) -> AppResult<Option<RunView>> {
    let sql = format!(
        "SELECT {RUN_COLS} FROM agents_dependabot_runs WHERE ?1 IS NULL OR status = ?1 ORDER BY id DESC LIMIT 1"
    );
    Ok(c.query_row(&sql, params![status], run_from_row).optional()?)
}

/// `(last ok finished_at, last ordinary failure after it)` for the schedule.
pub fn schedule_marks(c: &Connection) -> AppResult<(Option<String>, Option<String>)> {
    let last_ok: Option<String> = c
        .query_row("SELECT MAX(finished_at) FROM agents_dependabot_runs WHERE status = 'ok'", [], |r| r.get(0))
        .optional()?
        .flatten();
    let last_failed: Option<String> = c
        .query_row(
            "SELECT MAX(finished_at) FROM agents_dependabot_runs
             WHERE status = 'failed' AND (?1 IS NULL OR finished_at > ?1)",
            params![last_ok],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    Ok((last_ok, last_failed))
}

/// Enabled agents repositories as `(id, name, remote)`, plus their paths.
pub fn dossier_repos(c: &Connection) -> AppResult<Vec<(i64, String, Option<String>, String)>> {
    let mut st = c.prepare("SELECT id, name, remote, path FROM agents_repos WHERE enabled = 1 ORDER BY name")?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
