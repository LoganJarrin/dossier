//! Read-only questions about runs and threads, for agents' own commands and
//! for other modules (home, ambient, storage), so the state lists live next
//! to `RunState` instead of being copied into SQL elsewhere. Writes go
//! through `lifecycle`.

use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};

use super::help::model::Status as HelpStatus;
use super::model::{run_from_row, thread_from_row, Run, Thread, NOT_SIDE_SQL, RUN_COLS, THREAD_SELECT};
use super::state::{RunState, ACTIVE_SQL, LIVE_SQL, PENDING_SQL, TERMINAL_SQL};
use super::supervisor::Supervisor;

/// What an active-run check covers.
pub enum Scope<'a> {
    Thread(&'a str),
    Worktree(&'a str),
    Repo(i64),
}

/// Active runs (queued, live or paused) in `scope`.
pub fn active_runs(c: &Connection, scope: Scope<'_>) -> AppResult<i64> {
    let base = format!(
        "SELECT COUNT(*) FROM agents_runs r JOIN agents_threads t ON t.id = r.thread_id WHERE r.state IN ({ACTIVE_SQL}) AND "
    );
    Ok(match scope {
        Scope::Thread(id) => c.query_row(&format!("{base} t.id = ?1"), [id], |r| r.get(0))?,
        Scope::Worktree(path) => c.query_row(&format!("{base} t.worktree_path = ?1"), [path], |r| r.get(0))?,
        Scope::Repo(id) => c.query_row(&format!("{base} t.repo_id = ?1"), [id], |r| r.get(0))?,
    })
}

/// Refuse with `why` while `scope` has an active run.
pub fn ensure_inactive(c: &Connection, scope: Scope<'_>, why: &str) -> AppResult<()> {
    if active_runs(c, scope)? > 0 {
        return Err(AppError::Conflict(why.into()));
    }
    Ok(())
}

/// Whether any run anywhere is active (paused runs come back to their worktrees).
pub fn any_active(c: &Connection) -> AppResult<bool> {
    Ok(c.query_row(&format!("SELECT EXISTS(SELECT 1 FROM agents_runs WHERE state IN ({ACTIVE_SQL}))"), [], |r| r.get(0))?)
}

/// Is the thread busy: a process running for it now, or a run queued or
/// paused that will start later.
pub async fn is_busy(supervisor: &Supervisor, db: &Db, thread_id: &str) -> AppResult<bool> {
    if supervisor.live_run(thread_id).is_some() {
        return Ok(true);
    }
    let id = thread_id.to_string();
    db.call(move |c| Ok(active_runs(c, Scope::Thread(&id))? > 0)).await
}

/// Whether a repository is set up, so agents can run at all.
/// A thread's permission mode as it stands now; the owner can change it while a run works.
pub fn thread_permission_mode(c: &Connection, thread_id: &str) -> AppResult<String> {
    Ok(c.query_row("SELECT permission_mode FROM agents_threads WHERE id = ?1", [thread_id], |r| r.get(0))?)
}

pub fn has_repos(c: &Connection) -> AppResult<bool> {
    Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM agents_repos)", [], |r| r.get(0))?)
}

/// Runs by state, across every thread.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RunCounts {
    pub needs_you: i64,
    /// Starting or working.
    pub working: i64,
    pub queued: i64,
    pub paused: i64,
}

impl RunCounts {
    /// Runs holding (or about to hold) a process.
    pub fn live(&self) -> i64 {
        self.needs_you + self.working
    }
}

pub fn run_counts(c: &Connection) -> AppResult<RunCounts> {
    let mut st = c.prepare_cached("SELECT state, COUNT(*) FROM agents_runs GROUP BY state")?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
    let mut out = RunCounts::default();
    for (state, n) in rows {
        match state.parse::<RunState>() {
            Ok(RunState::NeedsYou) => out.needs_you += n,
            Ok(RunState::Starting | RunState::Working) => out.working += n,
            Ok(RunState::Queued) => out.queued += n,
            Ok(RunState::PausedLimit) => out.paused += n,
            Ok(RunState::Done | RunState::Failed | RunState::Cancelled) | Err(()) => {}
        }
    }
    Ok(out)
}

/// Threads waiting on the owner: a run asking for permission, or a help
/// request not yet answered. Newest first, at most `limit`, with the total.
pub fn needs_you(c: &Connection, limit: i64) -> AppResult<(Vec<Thread>, i64)> {
    let filter = format!(
        "t.archived = 0 AND (t.state = '{}' OR t.id IN (SELECT thread_id FROM agents_help_requests WHERE status = '{}'))",
        RunState::NeedsYou.as_str(),
        HelpStatus::Pending
    );
    let mut st = c.prepare(&format!("{THREAD_SELECT} WHERE {filter} ORDER BY t.updated_at DESC LIMIT ?1"))?;
    let threads = st.query_map([limit], thread_from_row)?.collect::<Result<Vec<_>, _>>()?;
    let total = c.query_row(&format!("SELECT COUNT(*) FROM agents_threads t WHERE {filter}"), [], |r| r.get(0))?;
    Ok((threads, total))
}

/// Unarchived threads with a run queued or live, the ones waiting on the
/// owner first, then newest.
pub fn running_threads(c: &Connection, limit: i64) -> AppResult<Vec<Thread>> {
    let sql = format!(
        "{THREAD_SELECT} WHERE t.archived = 0 AND {NOT_SIDE_SQL} AND t.state IN (?2,{LIVE_SQL})
         ORDER BY CASE t.state WHEN ?3 THEN 0 ELSE 1 END, t.updated_at DESC LIMIT ?1"
    );
    let mut st = c.prepare(&sql)?;
    let rows = st
        .query_map(params![limit, RunState::Queued.as_str(), RunState::NeedsYou.as_str()], thread_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// A thread's runs, oldest first.
pub fn thread_runs(c: &Connection, thread_id: &str) -> AppResult<Vec<Run>> {
    let mut st = c.prepare(&format!("SELECT {RUN_COLS} FROM agents_runs WHERE thread_id = ?1 ORDER BY id"))?;
    let v = st.query_map([thread_id], run_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

const REVIEW_WHERE: &str = "reviewed = 0 AND thread_id IN (SELECT id FROM agents_threads WHERE archived = 0 AND side_of_thread_id IS NULL)";

/// Finished runs not yet marked reviewed on unarchived threads, newest first.
pub fn review_inbox(c: &Connection, limit: i64) -> AppResult<Vec<Run>> {
    let mut st = c.prepare(&format!(
        "SELECT {RUN_COLS} FROM agents_runs WHERE state IN ({TERMINAL_SQL}) AND {REVIEW_WHERE}
         ORDER BY COALESCE(ended_at, created_at) DESC, id DESC LIMIT ?1"
    ))?;
    let runs = st.query_map([limit], run_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(runs)
}

pub fn review_count(c: &Connection) -> AppResult<i64> {
    Ok(c.query_row(&format!("SELECT COUNT(*) FROM agents_runs WHERE state IN ({TERMINAL_SQL}) AND {REVIEW_WHERE}"), [], |r| r.get(0))?)
}

/// Failed runs not yet marked reviewed on unarchived threads.
pub fn failed_review_count(c: &Connection) -> AppResult<i64> {
    Ok(c.query_row(&format!("SELECT COUNT(*) FROM agents_runs WHERE state = ?1 AND {REVIEW_WHERE}"), [RunState::Failed.as_str()], |r| r.get(0))?)
}

/// The thread's newest run that finished successfully.
pub fn last_done_run(c: &Connection, thread_id: &str) -> AppResult<Option<Run>> {
    Ok(c
        .query_row(
            &format!("SELECT {RUN_COLS} FROM agents_runs WHERE thread_id = ?1 AND state = ?2 ORDER BY id DESC LIMIT 1"),
            params![thread_id, RunState::Done.as_str()],
            run_from_row,
        )
        .optional()?)
}

/// The thread's newest run, in any state.
pub fn latest_run(c: &Connection, thread_id: &str) -> AppResult<Option<Run>> {
    Ok(c
        .query_row(&format!("SELECT {RUN_COLS} FROM agents_runs WHERE thread_id = ?1 ORDER BY id DESC LIMIT 1"), [thread_id], run_from_row)
        .optional()?)
}

/// The thread's newest run that has not started (queued or paused).
#[derive(Debug, Clone, PartialEq)]
pub struct PendingRun {
    pub id: i64,
    pub state: RunState,
    /// Bytes of prompt it holds so far.
    pub prompt_len: i64,
}

pub fn pending_run(c: &Connection, thread_id: &str) -> AppResult<Option<PendingRun>> {
    let row: Option<(i64, String, i64)> = c
        .query_row(
            &format!(
                "SELECT id, state, LENGTH(prompt) FROM agents_runs WHERE thread_id = ?1 AND state IN ({PENDING_SQL}) ORDER BY id DESC LIMIT 1"
            ),
            [thread_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    Ok(row.and_then(|(id, state, prompt_len)| state.parse().ok().map(|state| PendingRun { id, state, prompt_len })))
}

fn path_set(c: &Connection, sql: &str) -> AppResult<HashSet<String>> {
    let mut st = c.prepare(sql)?;
    let v = st.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<HashSet<_>, _>>()?;
    Ok(v)
}

/// Worktrees of unarchived threads.
pub fn open_worktrees(c: &Connection) -> AppResult<HashSet<String>> {
    path_set(c, "SELECT worktree_path FROM agents_threads WHERE archived = 0")
}

/// Worktrees a run is using or will use again: queued, live or paused.
pub fn live_worktrees(c: &Connection) -> AppResult<HashSet<String>> {
    path_set(
        c,
        &format!(
            "SELECT DISTINCT t.worktree_path FROM agents_runs r JOIN agents_threads t ON t.id = r.thread_id WHERE r.state IN ({ACTIVE_SQL})"
        ),
    )
}

/// Worktrees whose thread's pull request was merged (squash merges leave HEAD
/// outside the default branch, so git ancestry alone misses them).
pub fn merged_pr_worktrees(c: &Connection) -> AppResult<HashSet<String>> {
    path_set(
        c,
        "SELECT t.worktree_path FROM agents_thread_merge m JOIN agents_threads t ON t.id = m.thread_id
         WHERE m.pr_state = 'merged'",
    )
}

/// One repository's runs in a week (a run belongs to the week it ended in,
/// or was created in if still open).
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RepoRuns {
    pub repo: String,
    /// Threads with a run that finished successfully.
    pub finished: i64,
    /// Threads with a run that failed.
    pub failed: i64,
    pub runs: i64,
    pub cost_usd: Option<f64>,
}

/// Runs per repository in `[from, to)`, busiest first, and PRs merged then.
pub fn week_activity(c: &Connection, from: &str, to: &str) -> AppResult<(Vec<RepoRuns>, i64)> {
    let mut st = c.prepare_cached(
        "SELECT r.name,
                COUNT(DISTINCT CASE WHEN ru.state = ?3 THEN t.id END),
                COUNT(DISTINCT CASE WHEN ru.state = ?4 THEN t.id END),
                COUNT(*),
                SUM(ru.cost_usd)
         FROM agents_runs ru
         JOIN agents_threads t ON t.id = ru.thread_id
         JOIN agents_repos r ON r.id = t.repo_id
         WHERE COALESCE(ru.ended_at, ru.created_at) >= ?1 AND COALESCE(ru.ended_at, ru.created_at) < ?2
         GROUP BY r.name
         ORDER BY COUNT(*) DESC, r.name",
    )?;
    let repos = st
        .query_map(params![from, to, RunState::Done.as_str(), RunState::Failed.as_str()], |r| {
            Ok(RepoRuns { repo: r.get(0)?, finished: r.get(1)?, failed: r.get(2)?, runs: r.get(3)?, cost_usd: r.get(4)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let merged = c.query_row(
        "SELECT COUNT(*) FROM agents_thread_merge WHERE merged_at >= ?1 AND merged_at < ?2",
        params![from, to],
        |r| r.get(0),
    )?;
    Ok((repos, merged))
}

/// Pull requests from agent branches seen open in `[from, to)`, per repository name.
pub fn open_prs_by_repo(c: &Connection, from: &str, to: &str) -> AppResult<Vec<(String, i64)>> {
    let mut st = c.prepare_cached(
        "SELECT r.name, COUNT(*)
         FROM agents_remote_sessions s
         JOIN agents_repos r ON r.id = s.repo_id
         WHERE s.source = 'gh' AND s.state = 'pr_open' AND s.updated_at >= ?1 AND s.updated_at < ?2
         GROUP BY r.name",
    )?;
    let rows = st.query_map(params![from, to], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::agents::lifecycle::{self, Pause, PauseReason};
    use crate::modules::agents::testkit;

    fn setup(c: &Connection) -> AppResult<()> {
        assert!(!has_repos(c)?);
        testkit::repo(c, "r", None)?;
        assert!(has_repos(c)?);
        testkit::Thread { id: "a", worktree: "/w/a", ..Default::default() }.insert(c)?;
        testkit::Thread { id: "b", worktree: "/w/b", archived: true, ..Default::default() }.insert(c)?;
        Ok(())
    }

    fn run(c: &Connection, thread: &str, path: &[RunState]) -> AppResult<i64> {
        let id = lifecycle::queue_run(c, thread, "p")?.run_id;
        for s in path {
            lifecycle::transition_sync(c, id, *s, None)?;
        }
        Ok(id)
    }

    #[test]
    fn a_paused_run_keeps_its_worktree_live() {
        let db = crate::modules::test_db();
        db.with(|c| {
            setup(c)?;
            let id = run(c, "a", &[RunState::Starting, RunState::Working])?;
            lifecycle::pause_sync(c, id, &Pause { reason: PauseReason::Usage, resume_at: 1, note: "limit" })?;
            assert!(live_worktrees(c)?.contains("/w/a"), "a paused run comes back to its worktree");
            assert!(any_active(c)?);
            assert_eq!(open_worktrees(c)?, HashSet::from(["/w/a".to_string()]));
            lifecycle::transition_sync(c, id, RunState::Cancelled, None)?;
            assert!(live_worktrees(c)?.is_empty() && !any_active(c)?);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn counts_and_inboxes_follow_run_states() {
        let db = crate::modules::test_db();
        db.with(|c| {
            setup(c)?;
            let done = run(c, "a", &[RunState::Starting, RunState::Working, RunState::Done])?;
            run(c, "b", &[RunState::Starting, RunState::Working, RunState::Failed])?;
            let asking = run(c, "a", &[RunState::Starting, RunState::Working, RunState::NeedsYou])?;
            assert_eq!(run_counts(c)?, RunCounts { needs_you: 1, working: 0, queued: 0, paused: 0 });
            assert_eq!(run_counts(c)?.live(), 1);
            assert_eq!(review_inbox(c, 10)?.iter().map(|r| r.id).collect::<Vec<_>>(), vec![done], "archived threads stay out");
            assert_eq!(review_count(c)?, 1);
            assert_eq!(last_done_run(c, "a")?.map(|r| r.id), Some(done));
            let (threads, total) = needs_you(c, 5)?;
            assert_eq!((threads.len(), total), (1, 1));
            assert_eq!(running_threads(c, 5)?.len(), 1);
            assert_eq!(pending_run(c, "a")?, None);
            lifecycle::transition_sync(c, asking, RunState::Done, None)?;
            let q = run(c, "a", &[])?;
            assert_eq!(pending_run(c, "a")?, Some(PendingRun { id: q, state: RunState::Queued, prompt_len: 1 }));
            assert_eq!(needs_you(c, 5)?.1, 0);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn a_pending_help_request_needs_the_owner() {
        let db = crate::modules::test_db();
        db.with(|c| {
            setup(c)?;
            c.execute(
                "INSERT INTO agents_help_requests(thread_id, run_id, action, reason, details, params_json, dedupe_key, status, auto_approved, created_at)
                 VALUES ('a', 0, 'question', 'why', '', '{}', 'k', 'pending', 0, '2026-01-01T00:00:00.000Z')",
                [],
            )?;
            assert_eq!(needs_you(c, 5)?.1, 1);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn only_unreviewed_failed_runs_on_open_threads_count_as_failed_for_review() {
        let db = crate::modules::test_db();
        db.with(|c| {
            setup(c)?;
            run(c, "a", &[RunState::Starting, RunState::Working, RunState::Done])?;
            let failed = run(c, "a", &[RunState::Starting, RunState::Working, RunState::Failed])?;
            run(c, "b", &[RunState::Starting, RunState::Working, RunState::Failed])?;
            assert_eq!(failed_review_count(c)?, 1);
            c.execute("UPDATE agents_runs SET reviewed = 1 WHERE id = ?1", [failed])?;
            assert_eq!(failed_review_count(c)?, 0);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn week_activity_counts_threads_by_outcome() {
        let db = crate::modules::test_db();
        db.with(|c| {
            setup(c)?;
            run(c, "a", &[RunState::Starting, RunState::Working, RunState::Done])?;
            run(c, "a", &[RunState::Starting, RunState::Working, RunState::Failed])?;
            let (repos, merged) = week_activity(c, "2000-01-01", "2999-01-01")?;
            assert_eq!(repos.len(), 1);
            assert_eq!((repos[0].finished, repos[0].failed, repos[0].runs, merged), (1, 1, 2, 0));
            Ok(())
        })
        .unwrap();
    }
}
