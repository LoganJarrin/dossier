//! Auto-pull (per repo, off by default): before a new worktree is made from
//! the default branch, `git fetch origin <default>`; when the main checkout
//! is clean, on the default branch and behind origin by a fast-forward,
//! `git merge --ff-only` it. A dirty main checkout (untracked files count) or
//! one on another branch is never touched; the new worktree then branches
//! from `origin/<default>` instead. Every failure is logged and falls back
//! to the local default branch.

use std::path::Path;
use std::time::Duration;

use crate::core::proc;

use super::git::GIT_TIMEOUT;

const FETCH_TIMEOUT: Duration = Duration::from_secs(30);

/// What `decide` reads.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PullFacts {
    pub fetched: bool,
    /// Tip of `refs/heads/<default>`.
    pub local: Option<String>,
    /// Tip of `refs/remotes/origin/<default>` after the fetch.
    pub remote: Option<String>,
    /// The local tip is an ancestor of the remote one (a fast-forward is possible).
    pub behind_by_ff: bool,
    /// The remote tip is an ancestor of the local one (local is ahead or equal).
    pub remote_in_local: bool,
    /// The main checkout has the default branch checked out.
    pub main_on_default: bool,
    /// `git status --porcelain` printed nothing (untracked files count as dirty).
    pub main_clean: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullAction {
    /// Branch from the local default branch as it is.
    Nothing,
    /// Fast-forward the main checkout, then branch from the local default branch.
    FastForward,
    /// Leave the main checkout alone; branch from `origin/<default>`.
    UseRemote,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PullPlan {
    pub action: PullAction,
    /// What happened, for the log.
    pub note: String,
}

/// Decide what auto-pull does for `default`.
pub fn decide(default: &str, f: &PullFacts) -> PullPlan {
    let plan = |action, note: String| PullPlan { action, note };
    if !f.fetched {
        return plan(PullAction::Nothing, format!("fetching origin/{default} failed; using the local {default}"));
    }
    let Some(remote) = &f.remote else { return plan(PullAction::Nothing, format!("origin has no {default}; using the local {default}")) };
    let Some(local) = &f.local else { return plan(PullAction::UseRemote, format!("no local {default}; branching from origin/{default}")) };
    if local == remote || f.remote_in_local {
        return plan(PullAction::Nothing, format!("the local {default} is up to date with origin"));
    }
    if !f.behind_by_ff {
        return plan(PullAction::Nothing, format!("the local {default} and origin/{default} have diverged; left alone, using the local {default}"));
    }
    if !f.main_on_default {
        return plan(PullAction::UseRemote, format!("the main checkout is on another branch; left alone, branching from origin/{default}"));
    }
    if !f.main_clean {
        return plan(PullAction::UseRemote, format!("the main checkout has local changes; left alone, branching from origin/{default}"));
    }
    plan(PullAction::FastForward, format!("fast-forwarded the main checkout's {default} to origin/{default}"))
}

/// Where a new worktree branches from: the ref given to git and the name
/// stored as the thread's `base_ref` (so its diffs start there).
#[derive(Debug, Clone, PartialEq)]
pub struct StartPoint {
    pub git_ref: String,
    pub name: String,
}

impl StartPoint {
    pub fn local(default: &str) -> StartPoint {
        StartPoint { git_ref: default.to_string(), name: default.to_string() }
    }

    fn remote(default: &str) -> StartPoint {
        StartPoint { git_ref: format!("refs/remotes/origin/{default}"), name: format!("origin/{default}") }
    }
}

async fn git_out(dir: &Path, args: &[&str], timeout: Duration) -> Option<proc::Output> {
    match proc::exec("git", dir, args, timeout).await {
        Ok(o) => Some(o),
        Err(e) => {
            log::warn!("agents: auto-pull: git {} failed: {e}", args.first().copied().unwrap_or(""));
            None
        }
    }
}

async fn tip(dir: &Path, refname: &str) -> Option<String> {
    let spec = format!("{refname}^{{commit}}");
    git_out(dir, &["rev-parse", "--verify", "--quiet", &spec], GIT_TIMEOUT).await.filter(|o| o.ok()).map(|o| o.stdout.trim().to_string()).filter(|s| !s.is_empty())
}

/// `git merge-base --is-ancestor a b`; a git error reads as false.
async fn is_ancestor(dir: &Path, a: &str, b: &str) -> bool {
    git_out(dir, &["merge-base", "--is-ancestor", a, b], GIT_TIMEOUT).await.map(|o| o.ok()).unwrap_or(false)
}

/// Read the facts in the main checkout `dir` (fetching first).
pub async fn facts(dir: &Path, default: &str) -> PullFacts {
    let fetched = git_out(dir, &["fetch", "--quiet", "--no-tags", "origin", default], FETCH_TIMEOUT).await.map(|o| o.ok()).unwrap_or(false);
    let local = tip(dir, &format!("refs/heads/{default}")).await;
    let remote = tip(dir, &format!("refs/remotes/origin/{default}")).await;
    let (behind_by_ff, remote_in_local) = match (&local, &remote) {
        (Some(l), Some(r)) => (is_ancestor(dir, l, r).await, is_ancestor(dir, r, l).await),
        _ => (false, false),
    };
    let head = git_out(dir, &["symbolic-ref", "--quiet", "--short", "HEAD"], GIT_TIMEOUT).await;
    let main_on_default = head.map(|o| o.ok() && o.stdout.trim() == default).unwrap_or(false);
    // Fail closed: a status that can't be read counts as dirty.
    let status = git_out(dir, &["status", "--porcelain"], GIT_TIMEOUT).await;
    let main_clean = status.map(|o| o.ok() && o.stdout.trim().is_empty()).unwrap_or(false);
    PullFacts { fetched, local, remote, behind_by_ff, remote_in_local, main_on_default, main_clean }
}

/// Run auto-pull in the main checkout `dir` and say where the new worktree
/// branches from. Never fails: anything that goes wrong is logged and the
/// local default branch is used.
pub async fn prepare(dir: &Path, repo_name: &str, default: &str) -> StartPoint {
    let f = facts(dir, default).await;
    let plan = decide(default, &f);
    let point = match plan.action {
        PullAction::Nothing => StartPoint::local(default),
        PullAction::UseRemote => StartPoint::remote(default),
        PullAction::FastForward => {
            let target = format!("refs/remotes/origin/{default}");
            match git_out(dir, &["merge", "--ff-only", "--quiet", &target], GIT_TIMEOUT).await {
                Some(o) if o.ok() => StartPoint::local(default),
                Some(o) => {
                    log::warn!("agents: auto-pull in {repo_name}: the fast-forward failed ({}); branching from origin/{default}", o.stderr.trim());
                    return StartPoint::remote(default);
                }
                None => return StartPoint::remote(default),
            }
        }
    };
    log::info!("agents: auto-pull in {repo_name}: {}", plan.note);
    point
}

#[cfg(test)]
#[path = "auto_pull_tests.rs"]
mod tests;
