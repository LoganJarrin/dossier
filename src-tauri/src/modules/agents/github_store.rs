//! Database access for the GitHub loop (`agents_029_github_loop`): a
//! thread's issue, adopted PR branch and "Merge when checks pass" toggle
//! (`agents_thread_github`), the PR watch cursor (`agents_pr_watch`) and the
//! per-repo PR watch switch (`agents_repo_settings.pr_watch`).

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::core::error::AppResult;
use crate::core::time::now_rfc3339;

use super::pr_watch::Cursor;

/// What the GitHub loop keeps about one thread.
#[derive(Debug, Clone, Default, Serialize, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ThreadGithub {
    pub thread_id: String,
    /// The issue the thread was started from; its PR body says "Closes #n".
    pub issue_number: Option<i64>,
    /// "Work on PR": the existing PR branch Dossier pushes to.
    pub pr_branch: Option<String>,
    /// "Merge when checks pass".
    pub auto_merge: bool,
    /// Why auto-merge last turned itself off, if it did.
    pub auto_merge_note: Option<String>,
}

pub fn get(c: &Connection, thread_id: &str) -> AppResult<ThreadGithub> {
    let row = c
        .query_row(
            "SELECT issue_number, pr_branch, auto_merge, auto_merge_note FROM agents_thread_github WHERE thread_id = ?1",
            [thread_id],
            |r| Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, i64>(2)? != 0, r.get::<_, Option<String>>(3)?)),
        )
        .optional()?;
    let (issue_number, pr_branch, auto_merge, auto_merge_note) = row.unwrap_or_default();
    Ok(ThreadGithub { thread_id: thread_id.to_string(), issue_number, pr_branch, auto_merge, auto_merge_note })
}

fn ensure_row(c: &Connection, thread_id: &str) -> AppResult<()> {
    c.execute(
        "INSERT INTO agents_thread_github(thread_id, updated_at) VALUES (?1, ?2) ON CONFLICT(thread_id) DO NOTHING",
        params![thread_id, now_rfc3339()],
    )?;
    Ok(())
}

pub fn set_issue(c: &Connection, thread_id: &str, number: i64) -> AppResult<()> {
    ensure_row(c, thread_id)?;
    c.execute("UPDATE agents_thread_github SET issue_number = ?2, updated_at = ?3 WHERE thread_id = ?1", params![thread_id, number, now_rfc3339()])?;
    Ok(())
}

pub fn set_pr_branch(c: &Connection, thread_id: &str, branch: &str) -> AppResult<()> {
    ensure_row(c, thread_id)?;
    c.execute("UPDATE agents_thread_github SET pr_branch = ?2, updated_at = ?3 WHERE thread_id = ?1", params![thread_id, branch, now_rfc3339()])?;
    Ok(())
}

/// The adopted PR branch of a "Work on PR" thread.
pub fn pr_branch(c: &Connection, thread_id: &str) -> AppResult<Option<String>> {
    Ok(get(c, thread_id)?.pr_branch)
}

/// Turn "Merge when checks pass" on or off; either clears the old note.
pub fn set_auto_merge(c: &Connection, thread_id: &str, on: bool) -> AppResult<()> {
    ensure_row(c, thread_id)?;
    c.execute(
        "UPDATE agents_thread_github SET auto_merge = ?2, auto_merge_note = NULL, updated_at = ?3 WHERE thread_id = ?1",
        params![thread_id, on as i64, now_rfc3339()],
    )?;
    Ok(())
}

/// Auto-merge gave up: off, with the reason for the owner.
pub fn stop_auto_merge(c: &Connection, thread_id: &str, why: &str) -> AppResult<()> {
    ensure_row(c, thread_id)?;
    c.execute(
        "UPDATE agents_thread_github SET auto_merge = 0, auto_merge_note = ?2, updated_at = ?3 WHERE thread_id = ?1",
        params![thread_id, why, now_rfc3339()],
    )?;
    Ok(())
}

/// The per-repo PR watch switch; on unless turned off.
pub fn pr_watch_enabled(c: &Connection, repo_id: i64) -> AppResult<bool> {
    let v: Option<i64> = c.query_row("SELECT pr_watch FROM agents_repo_settings WHERE repo_id = ?1", [repo_id], |r| r.get(0)).optional()?;
    Ok(v.map(|v| v != 0).unwrap_or(true))
}

/// Turning it off forgets the repo's cursors, so turning it on again starts
/// from what is on GitHub then instead of replaying everything since.
pub fn set_pr_watch(c: &Connection, repo_id: i64, on: bool) -> AppResult<()> {
    c.execute(
        "INSERT INTO agents_repo_settings(repo_id, pr_watch) VALUES (?1, ?2) ON CONFLICT(repo_id) DO UPDATE SET pr_watch = excluded.pr_watch",
        params![repo_id, on as i64],
    )?;
    if !on {
        c.execute("DELETE FROM agents_pr_watch WHERE thread_id IN (SELECT id FROM agents_threads WHERE repo_id = ?1)", [repo_id])?;
    }
    Ok(())
}

fn ids_to_text(ids: &[i64]) -> String {
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

fn ids_from_text(s: &str) -> Vec<i64> {
    s.split(',').filter_map(|p| p.trim().parse().ok()).collect()
}

pub fn cursor(c: &Connection, thread_id: &str, pr_number: i64) -> AppResult<Option<Cursor>> {
    Ok(c
        .query_row(
            "SELECT review_id, comment_id, inline_id, conflict, pending_reviews, pending_inline FROM agents_pr_watch WHERE thread_id = ?1 AND pr_number = ?2",
            params![thread_id, pr_number],
            |r| {
                Ok(Cursor {
                    review_id: r.get(0)?,
                    comment_id: r.get(1)?,
                    inline_id: r.get(2)?,
                    conflict: r.get::<_, i64>(3)? != 0,
                    pending_reviews: ids_from_text(&r.get::<_, String>(4)?),
                    pending_inline: ids_from_text(&r.get::<_, String>(5)?),
                })
            },
        )
        .optional()?)
}

pub fn put_cursor(c: &Connection, thread_id: &str, pr_number: i64, cur: &Cursor) -> AppResult<()> {
    c.execute(
        "INSERT INTO agents_pr_watch(thread_id, pr_number, review_id, comment_id, inline_id, conflict, pending_reviews, pending_inline, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT(thread_id, pr_number) DO UPDATE SET review_id = excluded.review_id, comment_id = excluded.comment_id,
           inline_id = excluded.inline_id, conflict = excluded.conflict, pending_reviews = excluded.pending_reviews,
           pending_inline = excluded.pending_inline, updated_at = excluded.updated_at",
        params![
            thread_id,
            pr_number,
            cur.review_id,
            cur.comment_id,
            cur.inline_id,
            cur.conflict as i64,
            ids_to_text(&cur.pending_reviews),
            ids_to_text(&cur.pending_inline),
            now_rfc3339()
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::agents::testkit;

    #[test]
    fn thread_links_and_toggles() {
        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo_and_thread(c)?;
            assert_eq!(get(c, "t1")?, ThreadGithub { thread_id: "t1".into(), ..Default::default() });
            set_issue(c, "t1", 12)?;
            set_pr_branch(c, "t1", "feature/login")?;
            set_auto_merge(c, "t1", true)?;
            let g = get(c, "t1")?;
            assert_eq!((g.issue_number, g.pr_branch.as_deref(), g.auto_merge), (Some(12), Some("feature/login"), true));
            stop_auto_merge(c, "t1", "checks failed")?;
            let g = get(c, "t1")?;
            assert_eq!((g.auto_merge, g.auto_merge_note.as_deref()), (false, Some("checks failed")));
            set_auto_merge(c, "t1", true)?;
            assert_eq!(get(c, "t1")?.auto_merge_note, None, "turning it on again clears the note");
            assert_eq!(pr_branch(c, "t1")?.as_deref(), Some("feature/login"));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn watch_switch_defaults_on_and_off_forgets_cursors() {
        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo_and_thread(c)?;
            assert!(pr_watch_enabled(c, 1)?, "no settings row means on");
            let cur = Cursor { review_id: 5, comment_id: 7, inline_id: 9, conflict: true, pending_reviews: vec![3, 4], pending_inline: vec![8] };
            put_cursor(c, "t1", 4, &cur)?;
            assert_eq!(cursor(c, "t1", 4)?, Some(cur.clone()));
            assert_eq!(cursor(c, "t1", 5)?, None, "a different PR has its own cursor");
            set_pr_watch(c, 1, false)?;
            assert!(!pr_watch_enabled(c, 1)?);
            assert_eq!(cursor(c, "t1", 4)?, None);
            set_pr_watch(c, 1, true)?;
            assert!(pr_watch_enabled(c, 1)?);
            let s = crate::modules::agents::merge_store::get_settings(c, 1)?;
            assert_eq!(s.merge_method, crate::modules::agents::pr_format::MergeMethod::Squash, "the other settings keep their defaults");
            Ok(())
        })
        .unwrap();
    }
}
