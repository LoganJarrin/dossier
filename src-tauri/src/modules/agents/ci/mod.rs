//! GitHub CI, one module for every reader: `parse` (runs, checks, PR state),
//! `github` (the gh calls and failed logs), `prompt` (failing checks handed
//! to an agent), and here the PR poller. For finished threads it reads
//! `gh pr checks` when the thread has a PR, the branch's workflow runs when
//! it is pushed without one; it runs every 90 s but only calls gh while such
//! threads are open, and changes are announced through `lifecycle::touched`.
//! After each refresh, `pr_watch` reads the PR's reviews, comments and
//! mergeability (review feedback and conflicts wake the thread; "Merge when
//! checks pass" merges). The CI failures watch (`ci_watch`) and help
//! requests use the same parts.

pub mod github;
pub mod parse;
pub mod prompt;

use std::path::Path;
use std::time::Duration;

use rusqlite::{params, Connection};
use tauri::{AppHandle, State};

use crate::core::db::Db;
use crate::core::jobs;
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

use super::gh;
use super::git::git;
use super::handoff;
use super::lifecycle;
use super::merge_store::{self, MergeInfo};

pub use parse::{ci_state, checks_from_runs, failing, Check, CiState, RunRow};
pub use prompt::failing_checks_prompt;

pub const POLL_EVERY: Duration = Duration::from_secs(90);
const FIRST_POLL_DELAY: Duration = Duration::from_secs(20);
const MAX_TARGETS: i64 = 30;
const MAX_FAILED_LOGS: usize = 3;

/// A thread whose CI Dossier watches.
#[derive(Debug, Clone)]
pub struct Target {
    pub thread_id: String,
    pub slug: String,
    pub worktree: String,
    pub branch: String,
    pub pr_number: Option<i64>,
}

/// Open, finished threads with an open PR or no PR yet. With `only`, that one
/// thread regardless of run state.
pub fn targets(c: &Connection, only: Option<&str>) -> AppResult<Vec<Target>> {
    let mut st = c.prepare(&format!(
        "SELECT t.id, r.remote, t.worktree_path, t.branch, m.pr_number
         FROM agents_threads t JOIN agents_repos r ON r.id = t.repo_id
         LEFT JOIN agents_thread_merge m ON m.thread_id = t.id
         WHERE t.archived = 0 AND r.enabled = 1 AND t.side_of_thread_id IS NULL AND (?1 IS NULL OR t.id = ?1)
           AND (?1 IS NOT NULL OR t.state NOT IN ({ACTIVE_SQL}))
           AND (m.pr_state IS NULL OR m.pr_state IN ('none', 'open'))
         ORDER BY t.updated_at DESC LIMIT ?2",
        ACTIVE_SQL = super::state::ACTIVE_SQL
    ))?;
    let rows = st
        .query_map(params![only, MAX_TARGETS], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, Option<i64>>(4)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(thread_id, remote, worktree, branch, pr_number)| {
            let slug = gh::repo_slug(remote.as_deref())?;
            Some(Target { thread_id, slug, worktree, branch, pr_number })
        })
        .collect())
}

async fn pushed(dir: &Path, branch: &str) -> bool {
    let r = format!("refs/remotes/origin/{branch}");
    dir.is_dir() && git(dir, &["rev-parse", "--verify", "--quiet", &r]).await.is_ok()
}

/// Fetch and store the latest state for one target. True when it changed.
pub async fn refresh(db: &Db, t: &Target) -> AppResult<bool> {
    let (pr_state_now, checks) = match t.pr_number {
        Some(n) => {
            let s = github::pr_state(&t.slug, n).await?;
            if s != "open" {
                let id = t.thread_id.clone();
                return db.call(move |c| merge_store::set_pr_state(c, &id, &s)).await;
            }
            (Some("open"), github::pr_checks(&t.slug, n).await?)
        }
        None => {
            if gh::check_branch(&t.branch).is_err() || !pushed(Path::new(&t.worktree), &t.branch).await {
                return Ok(false);
            }
            (None, checks_from_runs(&github::recent_runs(&t.slug, Some(&t.branch)).await?))
        }
    };
    let id = t.thread_id.clone();
    db.call(move |c| merge_store::set_ci(c, &id, pr_state_now, ci_state(&checks), &checks)).await
}

pub async fn poll_once(app: &AppHandle, db: &Db) -> AppResult<()> {
    db.call(|c| handoff::sync_missing(c)).await?;
    let list = db.call(|c| targets(c, None)).await?;
    for t in list {
        match refresh(db, &t).await {
            Ok(true) => lifecycle::touched(app, db, &t.thread_id).await,
            Ok(false) => {}
            Err(e) => {
                log::info!("agents: CI poll for {} skipped: {e}", t.thread_id);
                continue;
            }
        }
        if let Err(e) = super::pr_watch::after_refresh(app, db, &t).await {
            log::info!("agents: PR watch for {} skipped: {e}", t.thread_id);
        }
    }
    Ok(())
}


/// Polls only while some thread has CI to watch, so an idle Dossier neither
/// probes the network nor calls gh every 90 s.
pub fn start_poller(app: AppHandle, db: Db) {
    let schedule = jobs::Every { first: FIRST_POLL_DELAY, every: POLL_EVERY, needs_network: true };
    let gate_db = db.clone();
    let ready = move || {
        let db = gate_db.clone();
        async move { db.call(|c| has_targets(c)).await }
    };
    jobs::spawn_when("agents.pr_checks", schedule, ready, move || {
        let (app, db) = (app.clone(), db.clone());
        async move { poll_once(&app, &db).await }
    });
}

/// Whether the poller has anything to read. Files missing handoffs first, as
/// `poll_once` does, so they keep landing while there is nothing to poll.
fn has_targets(c: &Connection) -> AppResult<bool> {
    handoff::sync_missing(c)?;
    Ok(!targets(c, None)?.is_empty())
}

#[tauri::command]
#[specta::specta]
pub async fn agents_merge_list(state: State<'_, AppState>) -> AppResult<Vec<MergeInfo>> {
    state.db.call(|c| merge_store::list_open(c)).await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_merge_get(state: State<'_, AppState>, thread_id: String) -> AppResult<Option<MergeInfo>> {
    gh::check_thread_id(&thread_id)?;
    state.db.call(move |c| merge_store::get_merge(c, &thread_id)).await
}

/// Refresh one thread's CI now (the "refresh" button).
#[tauri::command]
#[specta::specta]
pub async fn agents_ci_refresh(state: State<'_, AppState>, agents: State<'_, super::AgentsState>, thread_id: String) -> AppResult<Option<MergeInfo>> {
    gh::check_thread_id(&thread_id)?;
    let id = thread_id.clone();
    let found = state.db.call(move |c| targets(c, Some(&id))).await?;
    if let Some(t) = found.first() {
        if refresh(&state.db, t).await? {
            lifecycle::touched(&agents.app, &state.db, &thread_id).await;
        }
    }
    state.db.call(move |c| merge_store::get_merge(c, &thread_id)).await
}

/// The follow-up for the thread's failing checks, from a fresh read of its
/// CI, with the log tails of the failed runs.
async fn failing_checks_follow_up(db: &Db, thread_id: &str) -> AppResult<String> {
    let id = thread_id.to_string();
    let found = db.call(move |c| targets(c, Some(&id))).await?;
    let t = found.into_iter().next().ok_or_else(|| AppError::invalid("this thread has no pull request or pushed branch to check"))?;
    refresh(db, &t).await?;
    let id = thread_id.to_string();
    let merge = db.call(move |c| merge_store::get_merge(c, &id)).await?;
    let failed = failing(&merge.map(|m| m.checks).unwrap_or_default());
    if failed.is_empty() {
        return Err(AppError::invalid("no checks are failing right now"));
    }
    let logs = github::failing_logs(&t.slug, &failed, MAX_FAILED_LOGS).await;
    Ok(failing_checks_prompt(&failed, &logs))
}

/// Hand the thread's failing checks and their log tails to its agent, as a
/// follow-up (Review's "Send failing checks to agent").
#[tauri::command]
#[specta::specta]
pub async fn agents_send_failing_checks(state: State<'_, AppState>, agents: State<'_, super::AgentsState>, thread_id: String) -> AppResult<()> {
    gh::check_thread_id(&thread_id)?;
    let prompt = failing_checks_follow_up(&state.db, &thread_id).await?;
    super::threads::send_follow_up(&agents.app, &state.db, &agents.supervisor, thread_id, prompt).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_skip_live_archived_and_merged() {
        let db = crate::modules::test_db();
        db.with(|c| {
            c.execute("INSERT INTO agents_repos(name, path, remote) VALUES ('r', '/tmp/r', 'o/r'), ('g', '/tmp/g', 'https://gitlab.com/x')", [])?;
            for (id, repo, state, archived) in [("a", 1, "done", 0), ("b", 1, "working", 0), ("c", 1, "done", 1), ("d", 2, "done", 0), ("e", 1, "failed", 0)] {
                crate::modules::agents::testkit::Thread { id, repo_id: repo, state, archived: archived != 0, ..Default::default() }.insert(c)?;
            }
            merge_store::set_pr(c, "e", 3, "https://github.com/o/r/pull/3")?;
            let ids: Vec<String> = targets(c, None)?.into_iter().map(|t| t.thread_id).collect();
            assert_eq!(ids.len(), 2);
            assert!(ids.contains(&"a".to_string()) && ids.contains(&"e".to_string()));
            assert_eq!(targets(c, Some("b"))?.len(), 1);
            merge_store::set_pr_state(c, "e", "merged")?;
            assert!(targets(c, Some("e"))?.is_empty());
            Ok(())
        })
        .unwrap();
    }

    #[tokio::test]
    async fn no_follow_up_without_failing_checks() {
        let db = crate::modules::test_db();
        db.with(|c| {
            crate::modules::agents::testkit::repo(c, "local", None)?;
            crate::modules::agents::testkit::repo(c, "hub", Some("o/r"))?;
            for (id, repo_id) in [("a", 1), ("b", 2)] {
                // No such folder, so the branch counts as not pushed and gh is never called.
                crate::modules::agents::testkit::Thread { id, repo_id, state: "done", worktree: "/nonexistent/dossier-ci-test", ..Default::default() }.insert(c)?;
            }
            Ok(())
        })
        .unwrap();
        let no_remote = failing_checks_follow_up(&db, "a").await.unwrap_err();
        assert!(no_remote.to_string().contains("no pull request or pushed branch"), "{no_remote}");
        let nothing_failing = failing_checks_follow_up(&db, "b").await.unwrap_err();
        assert!(nothing_failing.to_string().contains("no checks are failing"), "{nothing_failing}");
    }
}
