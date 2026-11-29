//! Per-repo worktree lifecycle settings (`agents_repo_lifecycle`): the settle
//! script, run with `sh -c` in a thread's worktree when the thread settles
//! (for example `cargo clean`), and the auto-pull switch read by
//! `auto_pull`. A repo without a row has no script and auto-pull off.

use std::path::Path;
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

use super::store;

pub const DEFAULT_TIMEOUT_SECS: i64 = 300;
pub const MIN_TIMEOUT_SECS: i64 = 10;
pub const MAX_TIMEOUT_SECS: i64 = 3600;
pub const MAX_SCRIPT_CHARS: usize = 2000;
/// The settle script waits out the Undo toast (5 s) with some slack, since
/// what it does (deleting build output) can't be undone.
pub const UNDO_GRACE: Duration = Duration::from_secs(8);
/// Output kept in the log per stream.
const LOG_TAIL_CHARS: usize = 4000;

/// One settle script at a time across repos: several threads settling
/// together (the auto-settle pass) must not run `cargo clean` side by side
/// on an 8 GB Mac.
static SCRIPT_LOCK: std::sync::LazyLock<tokio::sync::Mutex<()>> = std::sync::LazyLock::new(|| tokio::sync::Mutex::new(()));

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RepoLifecycle {
    pub repo_id: i64,
    /// Shell command run in the worktree when a thread settles; empty for none.
    pub settle_script: String,
    pub settle_timeout_secs: i64,
    /// Before a new worktree: fetch the default branch and fast-forward a clean main checkout.
    pub auto_pull: bool,
}

#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RepoLifecycleInput {
    pub repo_id: i64,
    pub settle_script: String,
    pub settle_timeout_secs: Option<i64>,
    pub auto_pull: bool,
}

fn defaults(repo_id: i64) -> RepoLifecycle {
    RepoLifecycle { repo_id, settle_script: String::new(), settle_timeout_secs: DEFAULT_TIMEOUT_SECS, auto_pull: false }
}

/// The repo's settings (defaults until saved).
pub fn get(c: &Connection, repo_id: i64) -> AppResult<RepoLifecycle> {
    let row = c
        .query_row(
            "SELECT settle_script, settle_timeout_secs, auto_pull FROM agents_repo_lifecycle WHERE repo_id = ?1",
            [repo_id],
            |r| Ok(RepoLifecycle { repo_id, settle_script: r.get(0)?, settle_timeout_secs: r.get(1)?, auto_pull: r.get::<_, i64>(2)? != 0 }),
        )
        .optional()?;
    Ok(row.unwrap_or_else(|| defaults(repo_id)))
}

/// Validate the owner's input: the script is trimmed, at most
/// `MAX_SCRIPT_CHARS`, without NUL bytes; the timeout is 10 s to an hour.
pub fn check(input: &RepoLifecycleInput) -> AppResult<RepoLifecycle> {
    let script = input.settle_script.trim();
    if script.chars().count() > MAX_SCRIPT_CHARS {
        return Err(AppError::invalid(format!("the settle script is longer than {MAX_SCRIPT_CHARS} characters")));
    }
    if script.contains('\0') {
        return Err(AppError::invalid("the settle script contains a NUL byte"));
    }
    let timeout = input.settle_timeout_secs.unwrap_or(DEFAULT_TIMEOUT_SECS);
    if !(MIN_TIMEOUT_SECS..=MAX_TIMEOUT_SECS).contains(&timeout) {
        return Err(AppError::invalid(format!("the settle script timeout is {MIN_TIMEOUT_SECS} to {MAX_TIMEOUT_SECS} seconds")));
    }
    Ok(RepoLifecycle { repo_id: input.repo_id, settle_script: script.to_string(), settle_timeout_secs: timeout, auto_pull: input.auto_pull })
}

pub fn put(c: &Connection, s: &RepoLifecycle) -> AppResult<()> {
    store::get_repo(c, s.repo_id)?;
    c.execute(
        "INSERT INTO agents_repo_lifecycle(repo_id, settle_script, settle_timeout_secs, auto_pull) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(repo_id) DO UPDATE SET settle_script = excluded.settle_script, settle_timeout_secs = excluded.settle_timeout_secs, auto_pull = excluded.auto_pull",
        params![s.repo_id, s.settle_script, s.settle_timeout_secs, s.auto_pull as i64],
    )?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn agents_repo_lifecycle_get(state: State<'_, AppState>, repo_id: i64) -> AppResult<RepoLifecycle> {
    state
        .db
        .call(move |c| {
            store::get_repo(c, repo_id)?;
            get(c, repo_id)
        })
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_repo_lifecycle_set(state: State<'_, AppState>, input: RepoLifecycleInput) -> AppResult<RepoLifecycle> {
    let s = check(&input)?;
    state
        .db
        .call(move |c| {
            put(c, &s)?;
            get(c, s.repo_id)
        })
        .await
}

/// What a settle script run needs.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptRun {
    pub script: String,
    pub timeout: Duration,
    pub worktree: String,
}

/// What `script_for` reads about a settled thread.
#[derive(Debug, Clone, PartialEq)]
pub struct SettledThread {
    pub settled_at: Option<String>,
    pub side_chat: bool,
    pub archived: bool,
    pub worktree: String,
    pub repo_path: String,
    pub script: String,
    pub timeout_secs: i64,
    /// A run is queued, live or paused in the worktree (any thread).
    pub worktree_busy: bool,
}

/// Whether the settle script runs: the thread is still settled at the same
/// instant as when it settled (not undone or reopened), is not a side chat,
/// the repo has a script, and the worktree is a separate checkout nobody is
/// running in. `worktree_exists` is the filesystem check.
pub fn script_for(t: &SettledThread, settled_at: &str, worktree_exists: bool) -> Option<ScriptRun> {
    if t.side_chat || t.archived || t.settled_at.as_deref() != Some(settled_at) || t.script.trim().is_empty() || t.worktree_busy {
        return None;
    }
    if !worktree_exists || Path::new(&t.worktree) == Path::new(&t.repo_path) {
        return None;
    }
    let secs = t.timeout_secs.clamp(MIN_TIMEOUT_SECS, MAX_TIMEOUT_SECS) as u64;
    Some(ScriptRun { script: t.script.clone(), timeout: Duration::from_secs(secs), worktree: t.worktree.clone() })
}

/// The settled thread as `script_for` needs it; None when it is gone.
pub fn settled_thread(c: &Connection, thread_id: &str) -> AppResult<Option<SettledThread>> {
    let row = c
        .query_row(
            "SELECT t.settled_at, t.side_of_thread_id IS NOT NULL, t.archived, t.worktree_path, r.path, t.repo_id FROM agents_threads t
             JOIN agents_repos r ON r.id = t.repo_id WHERE t.id = ?1",
            [thread_id],
            |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, bool>(1)?, r.get::<_, i64>(2)? != 0, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, i64>(5)?)),
        )
        .optional()?;
    let Some((settled_at, side_chat, archived, worktree, repo_path, repo_id)) = row else { return Ok(None) };
    let s = get(c, repo_id)?;
    let busy = super::queries::active_runs(c, super::queries::Scope::Worktree(&worktree))? > 0;
    Ok(Some(SettledThread {
        settled_at,
        side_chat,
        archived,
        worktree,
        repo_path,
        script: s.settle_script,
        timeout_secs: s.settle_timeout_secs,
        worktree_busy: busy,
    }))
}

fn tail(s: &str) -> String {
    let n = s.chars().count();
    if n <= LOG_TAIL_CHARS {
        return s.to_string();
    }
    let rest: String = s.chars().skip(n - LOG_TAIL_CHARS).collect();
    format!("…{rest}")
}

/// Run the settle script once the Undo window passed, if the thread is
/// still settled from this same settle. Output and exit code go to the log.
pub fn after_settled(db: Db, thread_id: String) {
    tauri::async_runtime::spawn(async move {
        let tid = thread_id.clone();
        let first = match db.read(move |c| settled_thread(c, &tid)).await {
            Ok(Some(t)) => t,
            Ok(None) => return,
            Err(e) => return log::warn!("agents: settle script for {thread_id}: {e}"),
        };
        let Some(settled_at) = first.settled_at.clone() else { return };
        if first.side_chat || first.script.trim().is_empty() {
            return;
        }
        tokio::time::sleep(UNDO_GRACE).await;
        let _turn = SCRIPT_LOCK.lock().await;
        let tid = thread_id.clone();
        let now = match db.read(move |c| settled_thread(c, &tid)).await {
            Ok(Some(t)) => t,
            Ok(None) => return,
            Err(e) => return log::warn!("agents: settle script for {thread_id}: {e}"),
        };
        let exists = Path::new(&now.worktree).is_dir();
        let Some(run) = script_for(&now, &settled_at, exists) else {
            log::info!("agents: settle script for thread {thread_id} skipped (reopened, busy, or the worktree is gone)");
            return;
        };
        log::info!("agents: running the settle script in {} (thread {thread_id})", run.worktree);
        match crate::core::proc::exec("sh", Path::new(&run.worktree), &["-c", run.script.as_str()], run.timeout).await {
            Ok(out) if out.ok() => log::info!("agents: settle script in {} finished\nstdout: {}\nstderr: {}", run.worktree, tail(&out.stdout), tail(&out.stderr)),
            Ok(out) => log::warn!(
                "agents: settle script in {} exited with {}\nstdout: {}\nstderr: {}",
                run.worktree,
                out.code.map(|c| c.to_string()).unwrap_or_else(|| "a signal".into()),
                tail(&out.stdout),
                tail(&out.stderr)
            ),
            Err(e) => log::warn!("agents: settle script in {} failed: {e}", run.worktree),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::agents::testkit;

    fn input(script: &str, timeout: Option<i64>) -> RepoLifecycleInput {
        RepoLifecycleInput { repo_id: 1, settle_script: script.into(), settle_timeout_secs: timeout, auto_pull: true }
    }

    #[test]
    fn settings_are_validated_and_default_until_saved() {
        assert_eq!(check(&input("  cargo clean \n", None)).unwrap().settle_script, "cargo clean");
        assert_eq!(check(&input("", None)).unwrap().settle_timeout_secs, DEFAULT_TIMEOUT_SECS);
        assert!(matches!(check(&input(&"x".repeat(MAX_SCRIPT_CHARS + 1), None)), Err(AppError::Invalid(_))));
        assert!(matches!(check(&input("a\0b", None)), Err(AppError::Invalid(_))));
        assert!(matches!(check(&input("x", Some(5))), Err(AppError::Invalid(_))));
        assert!(matches!(check(&input("x", Some(MAX_TIMEOUT_SECS + 1))), Err(AppError::Invalid(_))));

        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo(c, "r", None)?;
            assert_eq!(get(c, 1)?, defaults(1));
            put(c, &check(&input("cargo clean", Some(60)))?)?;
            let s = get(c, 1)?;
            assert_eq!((s.settle_script.as_str(), s.settle_timeout_secs, s.auto_pull), ("cargo clean", 60, true));
            put(c, &check(&RepoLifecycleInput { auto_pull: false, ..input("", None) })?)?;
            assert_eq!(get(c, 1)?, defaults(1), "saving again replaces the row");
            assert!(matches!(put(c, &RepoLifecycle { repo_id: 9, ..defaults(9) }), Err(AppError::NotFound(_))));
            Ok(())
        })
        .unwrap();
    }

    fn settled() -> SettledThread {
        SettledThread {
            settled_at: Some("2026-11-29T10:00:00.000Z".into()),
            side_chat: false,
            archived: false,
            worktree: "/w/wt".into(),
            repo_path: "/w/repo".into(),
            script: "cargo clean".into(),
            timeout_secs: 60,
            worktree_busy: false,
        }
    }

    #[test]
    fn the_settle_script_runs_only_for_a_thread_still_settled_from_that_settle() {
        let at = "2026-11-29T10:00:00.000Z";
        let run = script_for(&settled(), at, true).expect("runs");
        assert_eq!((run.script.as_str(), run.timeout, run.worktree.as_str()), ("cargo clean", Duration::from_secs(60), "/w/wt"));
        assert_eq!(script_for(&settled(), "2026-11-29T10:05:00.000Z", true), None, "settled again since (or undone and redone)");
        assert_eq!(script_for(&SettledThread { settled_at: None, ..settled() }, at, true), None, "undone or reopened");
        assert_eq!(script_for(&SettledThread { side_chat: true, ..settled() }, at, true), None, "never for side chats");
        assert_eq!(script_for(&SettledThread { archived: true, ..settled() }, at, true), None);
        assert_eq!(script_for(&SettledThread { script: " ".into(), ..settled() }, at, true), None);
        assert_eq!(script_for(&SettledThread { worktree_busy: true, ..settled() }, at, true), None);
        assert_eq!(script_for(&settled(), at, false), None, "the worktree is gone");
        assert_eq!(script_for(&SettledThread { worktree: "/w/repo".into(), ..settled() }, at, true), None, "never in the main checkout");
        assert_eq!(script_for(&SettledThread { timeout_secs: 99_999, ..settled() }, at, true).unwrap().timeout, Duration::from_secs(MAX_TIMEOUT_SECS as u64));
    }

    #[test]
    fn settled_thread_reads_the_repo_script_and_busy_worktrees() {
        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo_and_thread(c)?;
            assert!(settled_thread(c, "nope")?.is_none());
            put(c, &check(&input("make clean", None))?)?;
            let t = settled_thread(c, "t1")?.unwrap();
            assert_eq!((t.settled_at, t.script.as_str(), t.worktree.as_str(), t.worktree_busy), (None, "make clean", "/tmp/wt", false));
            crate::modules::agents::lifecycle::queue_run(c, "t1", "go")?;
            assert!(settled_thread(c, "t1")?.unwrap().worktree_busy);
            Ok(())
        })
        .unwrap();
    }
}
