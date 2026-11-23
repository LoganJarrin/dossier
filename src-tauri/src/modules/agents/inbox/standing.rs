//! `agents_standing_threads`: the long-lived thread each automation source
//! keeps per repository (and per mail rule), with what was last sent to it.

use rusqlite::{params, Connection, OptionalExtension};

use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;
use crate::modules::agents::model::{thread_from_row, Thread, THREAD_SELECT};
use crate::modules::agents::store;

/// Migration `agents_018_standing_threads`: one table for every source,
/// filled from the three per-source places it replaces. Those stay in
/// place: the mail and Dependabot thread tables are no longer read, and
/// `agents_ci_repos` keeps its baseline while its `thread_id` goes unused.
pub const STANDING_THREADS_018: &str = "
CREATE TABLE agents_standing_threads (
  -- mail | ci | dependabot
  kind TEXT NOT NULL,
  -- The mail rule; 0 for sources with one thread per repository.
  owner_id INTEGER NOT NULL DEFAULT 0,
  repo_id INTEGER NOT NULL REFERENCES agents_repos(id) ON DELETE CASCADE,
  thread_id TEXT NOT NULL,
  -- What the last delivered message covered, and when it went out.
  last_fingerprint TEXT,
  last_sent_at TEXT,
  PRIMARY KEY (kind, owner_id, repo_id)
);
INSERT OR IGNORE INTO agents_standing_threads(kind, owner_id, repo_id, thread_id)
  SELECT 'mail', rule_id, repo_id, thread_id FROM agents_mail_rule_threads;
INSERT OR IGNORE INTO agents_standing_threads(kind, owner_id, repo_id, thread_id)
  SELECT 'ci', 0, repo_id, thread_id FROM agents_ci_repos WHERE thread_id IS NOT NULL;
INSERT OR IGNORE INTO agents_standing_threads(kind, owner_id, repo_id, thread_id, last_fingerprint, last_sent_at)
  SELECT 'dependabot', 0, repo_id, thread_id, last_fingerprint, last_sent_at FROM agents_dependabot_threads;
";

/// SQL that is true when the thread `<alias>.id` is a standing automation
/// thread; settle and cleanup leave those visible and their worktrees alone.
pub fn is_standing_sql(alias: &str) -> String {
    format!("EXISTS(SELECT 1 FROM agents_standing_threads st WHERE st.thread_id = {alias}.id)")
}

/// Which source a standing thread belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Mail,
    Ci,
    Dependabot,
    /// A scheduled prompt that continues one thread; `owner_id` is the schedule.
    Schedule,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Mail => "mail",
            Kind::Ci => "ci",
            Kind::Dependabot => "dependabot",
            Kind::Schedule => "schedule",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct StandingRow {
    pub thread_id: String,
    pub last_fingerprint: Option<String>,
    pub last_sent_at: Option<String>,
}

/// The standing thread if it can still take messages (it exists and is not
/// archived).
pub fn standing(c: &Connection, kind: Kind, owner_id: i64, repo_id: i64) -> AppResult<Option<StandingRow>> {
    let row: Option<StandingRow> = c
        .query_row(
            "SELECT thread_id, last_fingerprint, last_sent_at FROM agents_standing_threads WHERE kind = ?1 AND owner_id = ?2 AND repo_id = ?3",
            params![kind.as_str(), owner_id, repo_id],
            |r| Ok(StandingRow { thread_id: r.get(0)?, last_fingerprint: r.get(1)?, last_sent_at: r.get(2)? }),
        )
        .optional()?;
    let Some(row) = row else { return Ok(None) };
    match store::get_thread(c, &row.thread_id) {
        Ok(t) if !t.archived => Ok(Some(row)),
        Ok(_) | Err(AppError::NotFound(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// The thread a message reached, and what it covered.
pub(super) fn record(c: &Connection, kind: Kind, owner_id: i64, repo_id: i64, thread_id: &str, fingerprint: Option<&str>) -> AppResult<()> {
    c.execute(
        "INSERT INTO agents_standing_threads(kind, owner_id, repo_id, thread_id, last_fingerprint, last_sent_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(kind, owner_id, repo_id) DO UPDATE SET thread_id = excluded.thread_id,
           last_fingerprint = excluded.last_fingerprint, last_sent_at = excluded.last_sent_at",
        params![kind.as_str(), owner_id, repo_id, thread_id, fingerprint, now_rfc3339()],
    )?;
    Ok(())
}

/// Drop an owner's standing threads (a mail rule was deleted). The threads
/// themselves stay.
pub fn forget(c: &Connection, kind: Kind, owner_id: i64) -> AppResult<()> {
    c.execute("DELETE FROM agents_standing_threads WHERE kind = ?1 AND owner_id = ?2", params![kind.as_str(), owner_id])?;
    Ok(())
}

/// An owner's standing threads (archived ones too), by repository name.
pub fn threads_of(c: &Connection, kind: Kind, owner_id: i64) -> AppResult<Vec<Thread>> {
    let mut st = c.prepare(&format!(
        "{THREAD_SELECT} JOIN agents_standing_threads s ON s.thread_id = t.id WHERE s.kind = ?1 AND s.owner_id = ?2 ORDER BY r.name"
    ))?;
    let rows = st.query_map(params![kind.as_str(), owner_id], thread_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}
