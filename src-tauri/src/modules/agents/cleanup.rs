//! Worktree auto-cleanup: a daily job (no network) that removes the
//! worktrees of threads that are settled or archived with a merged PR, or
//! whose last activity is older than the setting (`agents.worktreeCleanupDays`,
//! default 14; 0 turns that inactivity rule off, the merged rule stays).
//! A worktree a standing automation thread uses (mail rule, CI, Dependabot)
//! is never removed for inactivity.
//!
//! Decided per worktree path, since several threads (and side chats) can
//! share one: every thread on it must qualify and no run may be using it.
//! Never removed, and reported in Settings → Agents with the reason: a
//! worktree with uncommitted changes (`git status --porcelain` not empty) or
//! commits not on `origin/<its branch>` (with no such ref, any commit beyond
//! the thread's base), one not on a `dossier/` branch (the owner's own
//! worktrees live in the same folder), one outside `~/worktrees`, the main
//! checkout, or any git error. Removal is `git worktree remove` without
//! `--force`, then the run checkpoints and rewind refs go
//! (`checkpoints::forget_worktree`). The branch stays, so a follow-up to the
//! thread checks it out again (`worktrees::restore`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, Utc};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::core::db::Db;
use crate::core::error::AppResult;
use crate::core::jobs;
use crate::core::AppState;

use super::git::git;

/// Days without activity before a worktree is removed; 0 is off.
pub const DAYS_KEY: &str = "agents.worktreeCleanupDays";
pub const DEFAULT_DAYS: i64 = 14;
/// The last run's report (`CleanupReport` as JSON).
pub const REPORT_KEY: &str = "agents.worktreeCleanupReport";
const JOB: &str = "agents.worktree_cleanup";
const AGENT_BRANCH_PREFIX: &str = "dossier/";

/// Why a worktree qualifies for removal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum RemoveReason {
    /// Every thread on it is settled or archived and its PR merged.
    Merged,
    /// No activity for this many days.
    Inactive { days: i64 },
}

/// Why a qualifying worktree was kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum KeepReason {
    /// A run is queued, live or paused in it.
    Busy,
    Uncommitted,
    /// Commits not on `origin/<branch>`.
    Unpushed { commits: i64 },
    /// No `origin/<branch>`, and the branch has commits beyond its base.
    NotOnRemote { commits: i64 },
    /// Detached, or a branch Dossier didn't make.
    NotAgentBranch,
    OutsideWorktrees,
    MainCheckout,
    GitError { message: String },
}

/// What `decide` reads about one worktree path, from the database and disk.
#[derive(Debug, Clone, PartialEq)]
pub struct PathFacts {
    pub exists: bool,
    pub is_main: bool,
    pub under_worktrees: bool,
    /// Every thread on the path is settled or archived.
    pub all_settled_or_archived: bool,
    /// A thread on the path has a merged PR.
    pub merged: bool,
    /// Days since the newest activity of any thread on the path; None when unreadable.
    pub inactive_days: Option<i64>,
    /// A run is queued, live or paused on the path.
    pub busy: bool,
    /// A standing automation thread uses the path: never removed for inactivity.
    pub standing: bool,
}

/// What git says about the worktree, each check failing on its own.
#[derive(Debug, Clone, PartialEq)]
pub struct GitFacts {
    /// The checked-out branch; None when detached.
    pub branch: Result<Option<String>, String>,
    /// `git status --porcelain` printed something.
    pub dirty: Result<bool, String>,
    /// `origin/<branch>` exists and HEAD has this many commits it lacks; or
    /// it doesn't exist and HEAD has this many beyond the base (`Missing`).
    pub unpushed: Result<Unpushed, String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Unpushed {
    Ahead(i64),
    Missing(i64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    /// Doesn't qualify; nothing to report.
    Skip,
    Remove(RemoveReason),
    Keep(RemoveReason, KeepReason),
}

/// Whether the path qualifies, by the database alone.
pub fn qualifies(f: &PathFacts, days: i64) -> Option<RemoveReason> {
    if !f.exists {
        return None;
    }
    if f.all_settled_or_archived && f.merged {
        return Some(RemoveReason::Merged);
    }
    match f.inactive_days {
        Some(d) if days > 0 && d > days && !f.standing => Some(RemoveReason::Inactive { days: d }),
        _ => None,
    }
}

/// Refusals that need no git.
pub fn refusal(f: &PathFacts) -> Option<KeepReason> {
    if f.is_main {
        Some(KeepReason::MainCheckout)
    } else if !f.under_worktrees {
        Some(KeepReason::OutsideWorktrees)
    } else if f.busy {
        Some(KeepReason::Busy)
    } else {
        None
    }
}

/// Refusals from git; any git error keeps the worktree.
pub fn git_refusal(g: &GitFacts) -> Option<KeepReason> {
    let err = |e: &String| Some(KeepReason::GitError { message: e.clone() });
    match &g.branch {
        Err(e) => return err(e),
        Ok(None) => return Some(KeepReason::NotAgentBranch),
        Ok(Some(b)) if !b.starts_with(AGENT_BRANCH_PREFIX) => return Some(KeepReason::NotAgentBranch),
        Ok(Some(_)) => {}
    }
    match &g.dirty {
        Err(e) => return err(e),
        Ok(true) => return Some(KeepReason::Uncommitted),
        Ok(false) => {}
    }
    match &g.unpushed {
        Err(e) => err(e),
        Ok(Unpushed::Ahead(n)) if *n > 0 => Some(KeepReason::Unpushed { commits: *n }),
        Ok(Unpushed::Missing(n)) if *n > 0 => Some(KeepReason::NotOnRemote { commits: *n }),
        Ok(_) => None,
    }
}

/// The whole decision for one path; `git` is only read once the path
/// qualifies and passes the checks that need no git.
pub fn decide(f: &PathFacts, days: i64, git: impl FnOnce() -> GitFacts) -> Decision {
    let Some(why) = qualifies(f, days) else { return Decision::Skip };
    if let Some(keep) = refusal(f) {
        return Decision::Keep(why, keep);
    }
    match git_refusal(&git()) {
        Some(keep) => Decision::Keep(why, keep),
        None => Decision::Remove(why),
    }
}

/// One thread row on a worktree path.
#[derive(Debug, Clone)]
struct ThreadRow {
    path: String,
    repo_path: String,
    repo_name: String,
    base_ref: String,
    title: String,
    settled_or_archived: bool,
    side: bool,
    activity: Option<DateTime<Utc>>,
    merged: bool,
    standing: bool,
}

/// One worktree path with the facts the database gives.
#[derive(Debug, Clone)]
pub struct PathRow {
    pub path: String,
    pub repo_path: String,
    pub repo_name: String,
    pub base_ref: String,
    pub title: String,
    pub all_settled_or_archived: bool,
    pub merged: bool,
    pub last_activity: Option<DateTime<Utc>>,
    pub busy: bool,
    /// A standing automation thread is on the path.
    pub standing: bool,
}

fn parse_time(s: Option<String>) -> Option<DateTime<Utc>> {
    s.and_then(|s| DateTime::parse_from_rfc3339(&s).ok()).map(|t| t.with_timezone(&Utc))
}

/// Worktree paths of enabled repos' threads, grouped.
pub fn paths(c: &Connection) -> AppResult<Vec<PathRow>> {
    let mut st = c.prepare(&format!(
        "SELECT t.worktree_path, t.repo_id, r.path, r.name, t.base_ref, t.title,
           t.archived = 1 OR t.settled_at IS NOT NULL, t.side_of_thread_id IS NOT NULL, t.updated_at,
           (SELECT MAX(COALESCE(x.ended_at, x.started_at, x.created_at)) FROM agents_runs x WHERE x.thread_id = t.id),
           COALESCE((SELECT m.pr_state = 'merged' FROM agents_thread_merge m WHERE m.thread_id = t.id), 0),
           {}
         FROM agents_threads t JOIN agents_repos r ON r.id = t.repo_id
         WHERE r.enabled = 1
         ORDER BY t.updated_at DESC",
        super::inbox::is_standing_sql("t")
    ))?;
    let rows = st
        .query_map([], |r| {
            let updated = parse_time(r.get(8)?);
            let run = parse_time(r.get(9)?);
            Ok(ThreadRow {
                path: r.get(0)?,
                repo_path: r.get(2)?,
                repo_name: r.get(3)?,
                base_ref: r.get(4)?,
                title: r.get(5)?,
                settled_or_archived: r.get(6)?,
                side: r.get(7)?,
                activity: updated.max(run),
                merged: r.get(10)?,
                standing: r.get(11)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let busy = super::queries::live_worktrees(c)?;
    let mut grouped: BTreeMap<String, Vec<ThreadRow>> = BTreeMap::new();
    for row in rows {
        grouped.entry(row.path.clone()).or_default().push(row);
    }
    Ok(grouped
        .into_iter()
        .filter_map(|(path, rows)| {
            // Newest first; the newest regular thread names the worktree.
            let named = rows.iter().find(|r| !r.side).or(rows.first())?.clone();
            Some(PathRow {
                busy: busy.contains(&path),
                all_settled_or_archived: rows.iter().all(|r| r.settled_or_archived),
                merged: rows.iter().any(|r| r.merged),
                standing: rows.iter().any(|r| r.standing),
                last_activity: rows.iter().filter_map(|r| r.activity).max(),
                path,
                repo_path: named.repo_path,
                repo_name: named.repo_name,
                base_ref: named.base_ref,
                title: named.title,
            })
        })
        .collect())
}

fn worktrees_root() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join("worktrees"))
}

/// The facts for a path, with the disk checks done here.
pub fn path_facts(p: &PathRow, now: DateTime<Utc>) -> PathFacts {
    let path = Path::new(&p.path);
    let exists = path.is_dir();
    let canon = std::fs::canonicalize(path).ok();
    let main = std::fs::canonicalize(&p.repo_path).ok();
    PathFacts {
        exists,
        is_main: canon.is_some() && canon == main,
        under_worktrees: match (worktrees_root(), &canon) {
            (Some(root), Some(c)) => {
                let root = std::fs::canonicalize(&root).unwrap_or(root);
                c.starts_with(&root) && *c != root
            }
            _ => false,
        },
        all_settled_or_archived: p.all_settled_or_archived,
        merged: p.merged,
        inactive_days: p.last_activity.map(|t| (now - t).num_days()),
        busy: p.busy,
        standing: p.standing,
    }
}

async fn count(dir: &Path, args: &[&str]) -> Result<i64, String> {
    let out = git(dir, args).await.map_err(|e| e.to_string())?;
    out.trim().parse::<i64>().map_err(|_| format!("git printed “{}” for a count", out.trim()))
}

/// Ask git about the worktree at `dir` (branch, status, unpushed commits).
pub async fn git_facts(dir: &Path, base_ref: &str) -> GitFacts {
    let branch = match crate::core::proc::exec("git", dir, &["symbolic-ref", "--quiet", "--short", "HEAD"], super::git::GIT_TIMEOUT).await {
        Ok(o) if o.ok() => Ok(Some(o.stdout.trim().to_string())),
        Ok(o) if o.code == Some(1) => Ok(None),
        Ok(o) => Err(format!("git symbolic-ref failed: {}", o.stderr.trim())),
        Err(e) => Err(e.to_string()),
    };
    let dirty = git(dir, &["status", "--porcelain"]).await.map(|s| !s.trim().is_empty()).map_err(|e| e.to_string());
    let unpushed = match &branch {
        Ok(Some(b)) => {
            let remote = format!("refs/remotes/origin/{b}");
            let has_remote = crate::core::proc::exec("git", dir, &["rev-parse", "--verify", "--quiet", &remote], super::git::GIT_TIMEOUT).await;
            match has_remote {
                Ok(o) if o.ok() => count(dir, &["rev-list", "--count", "HEAD", "--not", &remote]).await.map(Unpushed::Ahead),
                Ok(_) => count(dir, &["rev-list", "--count", "HEAD", "--not", base_ref]).await.map(Unpushed::Missing),
                Err(e) => Err(e.to_string()),
            }
        }
        Ok(None) => Ok(Unpushed::Ahead(0)),
        Err(e) => Err(e.clone()),
    };
    GitFacts { branch, dirty, unpushed }
}

/// A line of the report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CleanupEntry {
    pub path: String,
    pub repo_name: String,
    pub thread_title: String,
    pub reason: RemoveReason,
    /// Set on kept worktrees: why they stayed.
    pub kept: Option<KeepReason>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CleanupReport {
    pub ran_at: String,
    pub days: i64,
    pub removed: Vec<CleanupEntry>,
    pub kept: Vec<CleanupEntry>,
}

/// `worktrees::remove_clean` (no `--force`: git itself refuses on changes),
/// then the worktree's checkpoints and rewind refs, as the Worktrees page's
/// removal does.
async fn remove(db: &Db, repo_dir: &Path, path: &str) -> AppResult<()> {
    super::worktrees::remove_clean(repo_dir, path).await?;
    super::checkpoints::forget_worktree(db, repo_dir, path).await;
    Ok(())
}

/// One cleanup pass; the report is saved for Settings and returned.
pub async fn run(db: &Db) -> AppResult<CleanupReport> {
    let (rows, days) = db
        .read(|c| {
            let days = crate::core::settings::get::<i64>(c, DAYS_KEY).unwrap_or(DEFAULT_DAYS).max(0);
            Ok((paths(c)?, days))
        })
        .await?;
    let now = Utc::now();
    let mut report = CleanupReport { ran_at: super::lifecycle::instant(now), days, removed: Vec::new(), kept: Vec::new() };
    for row in rows {
        let facts = path_facts(&row, now);
        if qualifies(&facts, days).is_none() {
            continue;
        }
        // git is asked only about paths `decide` will read it for.
        let git = match refusal(&facts) {
            None => Some(git_facts(Path::new(&row.path), &row.base_ref).await),
            Some(_) => None,
        };
        let unread = || GitFacts { branch: Err("git was not asked".into()), dirty: Err("git was not asked".into()), unpushed: Err("git was not asked".into()) };
        let why = match decide(&facts, days, || git.unwrap_or_else(unread)) {
            Decision::Skip => continue,
            Decision::Keep(why, k) => {
                report.kept.push(CleanupEntry { path: row.path.clone(), repo_name: row.repo_name.clone(), thread_title: row.title.clone(), reason: why, kept: Some(k) });
                continue;
            }
            Decision::Remove(why) => why,
        };
        let entry = |kept| CleanupEntry { path: row.path.clone(), repo_name: row.repo_name.clone(), thread_title: row.title.clone(), reason: why.clone(), kept };
        // A run may have started while git was asked.
        let path = row.path.clone();
        if db.read(move |c| Ok(super::queries::live_worktrees(c)?.contains(&path))).await? {
            report.kept.push(entry(Some(KeepReason::Busy)));
            continue;
        }
        match remove(db, Path::new(&row.repo_path), &row.path).await {
            Ok(()) => {
                log::info!("agents: worktree cleanup removed {} ({:?})", row.path, why);
                report.removed.push(entry(None));
            }
            Err(e) => report.kept.push(entry(Some(KeepReason::GitError { message: e.to_string() }))),
        }
    }
    let saved = report.clone();
    db.call(move |c| crate::core::settings::put(c, REPORT_KEY, &saved)).await?;
    if !report.removed.is_empty() || !report.kept.is_empty() {
        log::info!("agents: worktree cleanup removed {} and kept {} worktree(s)", report.removed.len(), report.kept.len());
    }
    Ok(report)
}

/// Daily, on the clock (no network).
pub fn start(db: Db) {
    let schedule = jobs::Every { first: Duration::from_secs(15 * 60), every: Duration::from_secs(24 * 60 * 60), needs_network: false };
    jobs::spawn(JOB, schedule, move || {
        let db = db.clone();
        async move { run(&db).await }
    });
}

/// The last cleanup's report; None before the first run.
#[tauri::command]
#[specta::specta]
pub async fn agents_worktree_cleanup_report(state: State<'_, AppState>) -> AppResult<Option<CleanupReport>> {
    state.db.read(|c| Ok(crate::core::settings::get::<CleanupReport>(c, REPORT_KEY))).await
}

/// "Clean up now": run a pass (after one already running finishes).
#[tauri::command]
#[specta::specta]
pub async fn agents_worktree_cleanup_run(state: State<'_, AppState>) -> AppResult<CleanupReport> {
    let db = state.db.clone();
    let out = jobs::guarded(JOB, jobs::Mode::Wait, async move { run(&db).await }).await?;
    out.ok_or_else(|| crate::core::error::AppError::Internal("the cleanup did not run".into()))
}

#[cfg(test)]
#[path = "cleanup_tests.rs"]
mod tests;
