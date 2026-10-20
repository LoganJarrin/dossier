//! Database access for the CI failures watch: checks, each repository's
//! first-check baseline, handled run ids, and the on/off setting.

use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension, Row};

use super::model::{CheckSummary, CheckView, SentFailure};
use crate::core::error::AppResult;

/// Settings key (core `settings` table): `false` turns the watch off.
pub const ENABLED_KEY: &str = "agents.ciWatch.enabled";
/// Checks kept; older ones are pruned after each insert.
const KEEP_CHECKS: i64 = 30;
/// Handled run ids are kept this long (failures older than 48 h are never sent).
const KEEP_SEEN_DAYS: i64 = 7;
/// Sent failures listed in Settings.
const RECENT_LIMIT: i64 = 20;

/// A registered repository the watch reads.
#[derive(Debug, Clone)]
pub struct WatchedRepo {
    pub id: i64,
    pub name: String,
    pub remote: Option<String>,
    pub default_branch: String,
}

/// One handled run, ready to insert.
pub struct Seen<'a> {
    pub run_id: i64,
    pub outcome: &'a str,
    pub workflow: &'a str,
    pub branch: &'a str,
    pub title: &'a str,
    pub url: &'a str,
    pub thread_id: Option<&'a str>,
}

/// A finished check, ready to insert.
pub struct NewCheck<'a> {
    pub started_at: &'a str,
    pub finished_at: &'a str,
    pub status: &'a str,
    pub trigger: &'a str,
    pub error: Option<&'a str>,
    pub sent: i64,
    pub summary: &'a CheckSummary,
}

pub fn enabled(c: &Connection) -> bool {
    crate::core::settings::value(c, ENABLED_KEY).and_then(|v| v.as_bool()).unwrap_or(true)
}

/// Enabled agents repositories.
pub fn repos(c: &Connection) -> AppResult<Vec<WatchedRepo>> {
    let mut st = c.prepare("SELECT id, name, remote, default_branch FROM agents_repos WHERE enabled = 1 ORDER BY name")?;
    let rows = st
        .query_map([], |r| Ok(WatchedRepo { id: r.get(0)?, name: r.get(1)?, remote: r.get(2)?, default_branch: r.get(3)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Branches of every agent thread in the repository (archived ones too).
pub fn thread_branches(c: &Connection, repo_id: i64) -> AppResult<HashSet<String>> {
    let mut st = c.prepare("SELECT DISTINCT branch FROM agents_threads WHERE repo_id = ?1")?;
    let rows = st.query_map([repo_id], |r| r.get::<_, String>(0))?.collect::<Result<HashSet<_>, _>>()?;
    Ok(rows)
}

/// Run ids already handled for the repository.
pub fn handled(c: &Connection, repo_id: i64) -> AppResult<HashSet<i64>> {
    let mut st = c.prepare("SELECT run_id FROM agents_ci_seen WHERE repo_id = ?1")?;
    let rows = st.query_map([repo_id], |r| r.get::<_, i64>(0))?.collect::<Result<HashSet<_>, _>>()?;
    Ok(rows)
}

/// Whether the repository has had its first check (existing failures marked seen).
pub fn has_baseline(c: &Connection, repo_id: i64) -> AppResult<bool> {
    let at: Option<Option<String>> =
        c.query_row("SELECT baseline_at FROM agents_ci_repos WHERE repo_id = ?1", [repo_id], |r| r.get(0)).optional()?;
    Ok(at.flatten().is_some())
}

pub fn set_baseline(c: &Connection, repo_id: i64, at: &str) -> AppResult<()> {
    c.execute(
        "INSERT INTO agents_ci_repos(repo_id, baseline_at) VALUES (?1, ?2)
         ON CONFLICT(repo_id) DO UPDATE SET baseline_at = excluded.baseline_at",
        params![repo_id, at],
    )?;
    Ok(())
}

/// Record handled runs; a run already recorded keeps its first outcome.
pub fn mark_seen(c: &mut Connection, repo_id: i64, rows: &[Seen], at: &str) -> AppResult<()> {
    let tx = c.transaction()?;
    for s in rows {
        tx.execute(
            "INSERT OR IGNORE INTO agents_ci_seen(repo_id, run_id, outcome, workflow, branch, title, url, thread_id, handled_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![repo_id, s.run_id, s.outcome, s.workflow, s.branch, s.title, s.url, s.thread_id, at],
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub fn prune_seen(c: &Connection) -> AppResult<usize> {
    Ok(c.execute(
        "DELETE FROM agents_ci_seen WHERE handled_at < strftime('%Y-%m-%dT%H:%M:%fZ','now', ?1)",
        [format!("-{KEEP_SEEN_DAYS} days")],
    )?)
}

/// Failures sent to a thread, newest first.
pub fn recent_sent(c: &Connection) -> AppResult<Vec<SentFailure>> {
    let mut st = c.prepare(
        "SELECT s.run_id, r.name, s.workflow, s.branch, s.title, s.url, s.thread_id, t.title, s.handled_at
         FROM agents_ci_seen s JOIN agents_repos r ON r.id = s.repo_id
         LEFT JOIN agents_threads t ON t.id = s.thread_id
         WHERE s.outcome = 'sent' ORDER BY s.handled_at DESC, s.run_id DESC LIMIT ?1",
    )?;
    let rows = st
        .query_map([RECENT_LIMIT], |r| {
            Ok(SentFailure {
                run_id: r.get(0)?,
                dossier_repo: r.get(1)?,
                workflow: r.get(2)?,
                branch: r.get(3)?,
                title: r.get(4)?,
                url: r.get(5)?,
                thread_id: r.get(6)?,
                thread_title: r.get(7)?,
                sent_at: r.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

const CHECK_COLS: &str = "id, started_at, finished_at, status, trigger, error, sent, summary_json";

fn check_from_row(r: &Row) -> rusqlite::Result<CheckView> {
    let json: String = r.get(7)?;
    Ok(CheckView {
        id: r.get(0)?,
        started_at: r.get(1)?,
        finished_at: r.get(2)?,
        status: r.get(3)?,
        trigger: r.get(4)?,
        error: r.get(5)?,
        sent: r.get(6)?,
        summary: serde_json::from_str(&json).unwrap_or_default(),
    })
}

pub fn insert_check(c: &Connection, check: &NewCheck) -> AppResult<i64> {
    c.execute(
        "INSERT INTO agents_ci_checks(started_at, finished_at, status, trigger, error, sent, summary_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            check.started_at,
            check.finished_at,
            check.status,
            check.trigger,
            check.error,
            check.sent,
            serde_json::to_string(check.summary)?
        ],
    )?;
    let id = c.last_insert_rowid();
    c.execute(
        "DELETE FROM agents_ci_checks WHERE id NOT IN (SELECT id FROM agents_ci_checks ORDER BY id DESC LIMIT ?1)",
        [KEEP_CHECKS],
    )?;
    Ok(id)
}

pub fn latest_check(c: &Connection) -> AppResult<Option<CheckView>> {
    let sql = format!("SELECT {CHECK_COLS} FROM agents_ci_checks ORDER BY id DESC LIMIT 1");
    Ok(c.query_row(&sql, [], check_from_row).optional()?)
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
