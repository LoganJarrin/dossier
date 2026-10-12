//! Database access for the merge loop: per-thread PR and CI state
//! (`agents_thread_merge`) and per-repo merge/handoff settings
//! (`agents_repo_settings`).

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

use crate::core::error::AppResult;
use crate::core::time::now_rfc3339;

use super::ci::{Check, CiState};
use super::pr_format::MergeMethod;

/// PR and CI state of one thread. `pr_state` is `none`, `open`, `merged` or
/// `closed`.
#[derive(Debug, Clone, Serialize, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MergeInfo {
    pub thread_id: String,
    pub pr_number: Option<i64>,
    pub pr_url: Option<String>,
    pub pr_state: String,
    pub ci_state: CiState,
    pub checks: Vec<Check>,
    pub ci_checked_at: Option<String>,
    pub merged_at: Option<String>,
}

const MERGE_COLS: &str = "thread_id, pr_number, pr_url, pr_state, ci_state, checks_json, ci_checked_at, merged_at";

fn merge_from_row(r: &Row) -> rusqlite::Result<MergeInfo> {
    let checks_json: String = r.get(5)?;
    Ok(MergeInfo {
        thread_id: r.get(0)?,
        pr_number: r.get(1)?,
        pr_url: r.get(2)?,
        pr_state: r.get(3)?,
        ci_state: r.get(4)?,
        checks: serde_json::from_str(&checks_json).unwrap_or_default(),
        ci_checked_at: r.get(6)?,
        merged_at: r.get(7)?,
    })
}

pub fn get_merge(c: &Connection, thread_id: &str) -> AppResult<Option<MergeInfo>> {
    Ok(c.query_row(&format!("SELECT {MERGE_COLS} FROM agents_thread_merge WHERE thread_id = ?1"), [thread_id], merge_from_row)
        .optional()?)
}

/// Merge rows for every non-archived thread that has one.
pub fn list_open(c: &Connection) -> AppResult<Vec<MergeInfo>> {
    let cols = MERGE_COLS.split(", ").map(|col| format!("m.{col}")).collect::<Vec<_>>().join(", ");
    let mut st = c.prepare(&format!(
        "SELECT {cols} FROM agents_thread_merge m JOIN agents_threads t ON t.id = m.thread_id WHERE t.archived = 0"
    ))?;
    let v = st.query_map([], merge_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

/// Record a freshly opened (or adopted) pull request.
pub fn set_pr(c: &Connection, thread_id: &str, number: i64, url: &str) -> AppResult<()> {
    c.execute(
        "INSERT INTO agents_thread_merge(thread_id, pr_number, pr_url, pr_state, ci_state, updated_at)
         VALUES (?1, ?2, ?3, 'open', 'pending', ?4)
         ON CONFLICT(thread_id) DO UPDATE SET pr_number = excluded.pr_number, pr_url = excluded.pr_url,
           pr_state = 'open', ci_state = 'pending', merged_at = NULL, updated_at = excluded.updated_at",
        params![thread_id, number, url, now_rfc3339()],
    )?;
    Ok(())
}

/// Store CI (and optionally PR) state. Returns true when anything changed.
pub fn set_ci(c: &Connection, thread_id: &str, pr_state: Option<&str>, ci: CiState, checks: &[Check]) -> AppResult<bool> {
    let before = get_merge(c, thread_id)?;
    let now = now_rfc3339();
    c.execute(
        "INSERT INTO agents_thread_merge(thread_id, pr_state, ci_state, checks_json, ci_checked_at, updated_at)
         VALUES (?1, COALESCE(?2, 'none'), ?3, ?4, ?5, ?5)
         ON CONFLICT(thread_id) DO UPDATE SET
           pr_state = CASE WHEN pr_state = 'merged' THEN pr_state ELSE COALESCE(?2, pr_state) END, ci_state = excluded.ci_state,
           checks_json = excluded.checks_json, ci_checked_at = excluded.ci_checked_at, updated_at = excluded.updated_at",
        params![thread_id, pr_state, ci, serde_json::to_string(checks)?, now],
    )?;
    let changed = match before {
        None => true,
        Some(b) => b.ci_state != ci || b.checks != checks || pr_state.map(|p| p != b.pr_state).unwrap_or(false),
    };
    Ok(changed)
}

/// Record a PR that was merged or closed outside Dossier. True when changed.
pub fn set_pr_state(c: &Connection, thread_id: &str, pr_state: &str) -> AppResult<bool> {
    let now = now_rfc3339();
    let n = c.execute(
        "UPDATE agents_thread_merge SET pr_state = ?2, updated_at = ?3,
           merged_at = CASE WHEN ?2 = 'merged' THEN COALESCE(merged_at, ?3) ELSE merged_at END
         WHERE thread_id = ?1 AND pr_state != ?2 AND pr_state != 'merged'",
        params![thread_id, pr_state, now],
    )?;
    Ok(n > 0)
}

/// Record the PR as merged; `lifecycle::merged_sync` archives the thread
/// alongside.
pub(super) fn set_merged(c: &Connection, thread_id: &str) -> AppResult<()> {
    let now = now_rfc3339();
    c.execute(
        "INSERT INTO agents_thread_merge(thread_id, pr_state, ci_state, merged_at, updated_at)
         VALUES (?1, 'merged', 'none', ?2, ?2)
         ON CONFLICT(thread_id) DO UPDATE SET pr_state = 'merged', merged_at = COALESCE(merged_at, ?2), updated_at = ?2",
        params![thread_id, now],
    )?;
    Ok(())
}

/// Per-repo settings for merging and handoff notes.
#[derive(Debug, Clone, Serialize, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RepoMergeSettings {
    pub repo_id: i64,
    pub merge_method: MergeMethod,
    pub handoff_enabled: bool,
    pub handoff_path: String,
}

pub fn get_settings(c: &Connection, repo_id: i64) -> AppResult<RepoMergeSettings> {
    let row = c
        .query_row(
            "SELECT merge_method, handoff_enabled, handoff_path FROM agents_repo_settings WHERE repo_id = ?1",
            [repo_id],
            |r| Ok((r.get::<_, MergeMethod>(0)?, r.get::<_, i64>(1)? != 0, r.get::<_, String>(2)?)),
        )
        .optional()?;
    let (merge_method, handoff_enabled, handoff_path) = row.unwrap_or_else(|| (MergeMethod::default(), false, String::new()));
    Ok(RepoMergeSettings { repo_id, merge_method, handoff_enabled, handoff_path })
}

pub fn put_settings(c: &Connection, s: &RepoMergeSettings) -> AppResult<()> {
    c.execute(
        "INSERT INTO agents_repo_settings(repo_id, merge_method, handoff_enabled, handoff_path) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(repo_id) DO UPDATE SET merge_method = excluded.merge_method,
           handoff_enabled = excluded.handoff_enabled, handoff_path = excluded.handoff_path",
        params![s.repo_id, s.merge_method, s.handoff_enabled as i64, s.handoff_path],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::Db;

    fn db() -> Db {
        let db = crate::modules::test_db();
        db.with(|c| {
            crate::modules::agents::testkit::repo_and_thread(c)?;
            Ok(())
        })
        .unwrap();
        db
    }

    fn check(bucket: &str) -> Check {
        Check { name: "ci".into(), bucket: bucket.into(), link: String::new() }
    }

    #[test]
    fn pr_then_ci_then_merge() {
        db().with(|c| {
            assert!(get_merge(c, "t1")?.is_none());
            set_pr(c, "t1", 4, "https://github.com/o/r/pull/4")?;
            let m = get_merge(c, "t1")?.unwrap();
            assert_eq!((m.pr_number, m.pr_state.as_str(), m.ci_state), (Some(4), "open", CiState::Pending));
            assert!(set_ci(c, "t1", Some("open"), CiState::Pass, &[check("pass")])?);
            assert!(!set_ci(c, "t1", Some("open"), CiState::Pass, &[check("pass")])?);
            assert!(set_ci(c, "t1", None, CiState::Fail, &[check("fail")])?);
            assert_eq!(get_merge(c, "t1")?.unwrap().ci_state, CiState::Fail);
            assert_eq!(list_open(c)?.len(), 1);
            assert!(set_pr_state(c, "t1", "closed")?);
            assert!(!set_pr_state(c, "t1", "closed")?);
            crate::modules::agents::lifecycle::merged_sync(c, "t1")?;
            assert_eq!(get_merge(c, "t1")?.unwrap().pr_state, "merged");
            assert!(list_open(c)?.is_empty());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn ci_without_pr_and_settings_defaults() {
        db().with(|c| {
            assert!(set_ci(c, "t1", None, CiState::Pending, &[check("pending")])?);
            assert_eq!(get_merge(c, "t1")?.unwrap().pr_state, "none");
            let s = get_settings(c, 1)?;
            assert_eq!((s.merge_method, s.handoff_enabled), (MergeMethod::Squash, false));
            put_settings(c, &RepoMergeSettings { repo_id: 1, merge_method: MergeMethod::Rebase, handoff_enabled: true, handoff_path: "masterinfo.md".into() })?;
            assert_eq!(get_settings(c, 1)?.merge_method, MergeMethod::Rebase);
            Ok(())
        })
        .unwrap();
    }
}
