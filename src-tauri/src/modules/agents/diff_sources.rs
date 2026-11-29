//! What the diff pane can show: one run (between its checkpoints), the
//! uncommitted work (worktree against HEAD), the branch against its base,
//! or a single commit on the branch.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::State;

use crate::core::error::{AppError, AppResult};
use crate::core::proc;
use crate::core::text::tail;
use crate::core::AppState;

use super::checkpoints;
use super::diff::{branch_diff, tree_diff, worktree_diff};
use super::git::{git, parse_numstat, parse_oneline, GIT_TIMEOUT};
use super::model::{CommitEntry, FileDiff, Repo, Run, Thread};
use super::repos;
use super::store;

/// Newest commits the Commit picker lists.
pub const MAX_COMMITS: usize = 100;

/// One run's changes, or why there are none to show.
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RunDiff {
    /// False when the run has no usable checkpoint; `reason` says why.
    pub available: bool,
    pub reason: Option<String>,
    /// The run is still going, so its end is the worktree as it is now.
    pub live: bool,
    pub files: Vec<FileDiff>,
}

impl RunDiff {
    fn unavailable(reason: &str) -> RunDiff {
        RunDiff { available: false, reason: Some(reason.to_string()), live: false, files: Vec::new() }
    }
}

/// "+12 −3 · 4 files" for a finished run with both checkpoints.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RunDiffStat {
    pub files: i64,
    pub insertions: i64,
    pub deletions: i64,
}

pub const NO_CHECKPOINT: &str = "No checkpoint for this run. Runs from before checkpoints, or whose snapshot failed, have none.";
const CHECKPOINT_GONE: &str = "This run's checkpoint was cleaned up when its worktree was removed or its PR merged.";
const NO_END: &str = "This run ended without an end checkpoint.";

/// A commit SHA as typed: 7 to 40 hex digits.
pub fn check_sha(sha: &str) -> AppResult<&str> {
    let sha = sha.trim();
    if (7..=40).contains(&sha.len()) && sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(sha)
    } else {
        Err(AppError::invalid("a commit SHA is 7 to 40 hex characters"))
    }
}

/// The full SHA of `sha`, which must be a commit reachable from HEAD.
pub async fn resolve_commit(dir: &Path, sha: &str) -> AppResult<String> {
    let sha = check_sha(sha)?;
    let full = git(dir, &["rev-parse", "--verify", "--quiet", &format!("{sha}^{{commit}}")])
        .await
        .map_err(|_| AppError::invalid("that commit is not in this repository"))?;
    let full = full.trim().to_string();
    let out = proc::exec("git", dir, &["merge-base", "--is-ancestor", full.as_str(), "HEAD"], GIT_TIMEOUT).await?;
    match out.code {
        Some(0) => Ok(full),
        Some(1) => Err(AppError::invalid("that commit is not on this thread's branch")),
        _ => Err(AppError::External(format!("git merge-base failed: {}", tail(&out.stderr, 400)))),
    }
}

async fn has_commit(dir: &Path, sha: &str) -> bool {
    git(dir, &["cat-file", "-e", &format!("{sha}^{{commit}}")]).await.is_ok()
}

/// The diff between a run's checkpoints. A run still going is compared with
/// the worktree as it is now (a snapshot that moves no ref).
pub async fn run_diff(dir: &Path, run_id: i64, start: Option<&str>, end: Option<&str>, live: bool, ignore_whitespace: bool) -> AppResult<RunDiff> {
    let Some(start) = start else { return Ok(RunDiff::unavailable(NO_CHECKPOINT)) };
    if !has_commit(dir, start).await {
        return Ok(RunDiff::unavailable(CHECKPOINT_GONE));
    }
    let (end, live) = match end {
        Some(e) if !live => {
            if !has_commit(dir, e).await {
                return Ok(RunDiff::unavailable(CHECKPOINT_GONE));
            }
            (e.to_string(), false)
        }
        _ if live => (checkpoints::commit_worktree(dir, &format!("dossier run {run_id} now")).await?, true),
        _ => return Ok(RunDiff::unavailable(NO_END)),
    };
    let files = tree_diff(dir, start, &end, ignore_whitespace).await?;
    Ok(RunDiff { available: true, reason: None, live, files })
}

/// Counts for the run's "Changes" link; None without both checkpoints.
pub async fn run_diff_stat(dir: &Path, start: &str, end: &str) -> Option<RunDiffStat> {
    let raw = git(dir, &["diff", "--numstat", start, end, "--"]).await.ok()?;
    let entries = parse_numstat(&raw);
    Some(RunDiffStat {
        files: entries.len() as i64,
        insertions: entries.iter().filter_map(|e| e.insertions).sum(),
        deletions: entries.iter().filter_map(|e| e.deletions).sum(),
    })
}

/// Commits on the branch since it left `base_ref`, newest first, at most [`MAX_COMMITS`].
pub async fn branch_commits(dir: &Path, base_ref: &str) -> AppResult<Vec<CommitEntry>> {
    let base = git(dir, &["merge-base", base_ref, "HEAD"]).await.unwrap_or_else(|_| base_ref.to_string());
    let limit = MAX_COMMITS.to_string();
    let log = git(dir, &["log", "--no-decorate", "--format=%H %s", "-n", &limit, &format!("{}..HEAD", base.trim())]).await?;
    Ok(parse_oneline(&log))
}

/// One commit against its first parent (a root commit against the empty tree).
pub async fn commit_diff(dir: &Path, sha: &str, ignore_whitespace: bool) -> AppResult<Vec<FileDiff>> {
    let full = resolve_commit(dir, sha).await?;
    let from = match git(dir, &["rev-parse", "--verify", "--quiet", &format!("{full}^1")]).await {
        Ok(parent) => parent.trim().to_string(),
        Err(_) => git(dir, &["hash-object", "-t", "tree", "/dev/null"]).await?.trim().to_string(),
    };
    tree_diff(dir, &from, &full, ignore_whitespace).await
}

/// The worktree when it still exists, otherwise the main checkout (the
/// checkpoint refs and objects live in the shared repository).
fn work_dir(thread: &Thread, repo: &Repo) -> PathBuf {
    let wt = PathBuf::from(&thread.worktree_path);
    if wt.is_dir() { wt } else { repos::repo_dir(repo).to_path_buf() }
}

async fn load_run(state: &AppState, run_id: i64) -> AppResult<(Run, Thread, Repo)> {
    state
        .db
        .call(move |c| {
            let run = store::get_run(c, run_id)?;
            let thread = store::get_thread(c, &run.thread_id)?;
            let repo = store::get_repo(c, thread.repo_id)?;
            Ok((run, thread, repo))
        })
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_run_diff(state: State<'_, AppState>, run_id: i64, ignore_whitespace: Option<bool>) -> AppResult<RunDiff> {
    let (run, thread, repo) = load_run(&state, run_id).await?;
    let dir = work_dir(&thread, &repo);
    let live = !run.state.is_terminal() && Path::new(&thread.worktree_path).is_dir();
    run_diff(&dir, run_id, run.start_sha.as_deref(), run.end_sha.as_deref(), live, ignore_whitespace.unwrap_or(false)).await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_run_diff_stat(state: State<'_, AppState>, run_id: i64) -> AppResult<Option<RunDiffStat>> {
    let (run, thread, repo) = load_run(&state, run_id).await?;
    let (Some(start), Some(end)) = (run.start_sha.as_deref(), run.end_sha.as_deref()) else { return Ok(None) };
    if !run.state.is_terminal() {
        return Ok(None);
    }
    Ok(run_diff_stat(&work_dir(&thread, &repo), start, end).await)
}

#[tauri::command]
#[specta::specta]
pub async fn agents_thread_commits(state: State<'_, AppState>, thread_id: String) -> AppResult<Vec<CommitEntry>> {
    let thread = state.db.call(move |c| store::get_thread(c, &thread_id)).await?;
    let dir = Path::new(&thread.worktree_path);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    branch_commits(dir, &thread.base_ref).await
}

/// `source`: "uncommitted" (worktree against HEAD, untracked files too),
/// "branch" (since the base branch) or "commit" (`sha`, which must be on
/// the branch). `ignore_whitespace` runs `git diff -w`.
#[tauri::command]
#[specta::specta]
pub async fn agents_thread_diff_source(
    state: State<'_, AppState>,
    thread_id: String,
    source: String,
    sha: Option<String>,
    ignore_whitespace: Option<bool>,
) -> AppResult<Vec<FileDiff>> {
    let ws = ignore_whitespace.unwrap_or(false);
    if source == "commit" {
        check_sha(sha.as_deref().unwrap_or(""))?;
    } else if source != "uncommitted" && source != "branch" {
        return Err(AppError::invalid("diff source must be uncommitted, branch or commit"));
    }
    let thread = state.db.call(move |c| store::get_thread(c, &thread_id)).await?;
    let dir = Path::new(&thread.worktree_path);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    match source.as_str() {
        "uncommitted" => worktree_diff(dir, "HEAD", ws).await,
        "branch" => branch_diff(dir, &thread.base_ref, ws).await,
        _ => commit_diff(dir, sha.as_deref().unwrap_or(""), ws).await,
    }
}

#[cfg(test)]
#[path = "diff_sources_tests.rs"]
mod tests;
