//! Close the loop from Review: push `dossier/<slug>` and open a PR with
//! `gh pr create`, then merge it with `gh pr merge` once checks pass, archive
//! the thread and remove its worktree.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::State;

use crate::core::db::Db;
use crate::core::proc::exec;
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

use super::ci;
use super::gh::{self, argv, describe_gh_error, GH_TIMEOUT, MERGE_TIMEOUT};
use super::git::{self, git, parse_porcelain};
use super::github_store::{self, ThreadGithub};
use super::handoff;
use super::issues;
use super::lifecycle;
use super::merge_store::{self, MergeInfo, RepoMergeSettings};
use super::model::{Repo, Run, Thread};
use super::ci::{ci_state, CiState};
use super::pr_format::{parse_pr_url, pr_body, pr_title, PrBodyInput};
use super::queries;
use super::repos;
use super::store;
use super::worktrees;
use super::AgentsState;

/// Everything the PR commands need about one thread.
struct Ctx {
    thread: Thread,
    repo: Repo,
    merge: Option<MergeInfo>,
    last_done: Option<Run>,
    settings: RepoMergeSettings,
    github: ThreadGithub,
}

async fn load(db: &Db, thread_id: &str) -> AppResult<Ctx> {
    let id = thread_id.to_string();
    db.call(move |c| {
            let thread = store::get_thread(c, &id)?;
            let repo = store::get_repo(c, thread.repo_id)?;
            let merge = merge_store::get_merge(c, &id)?;
            let last_done = queries::last_done_run(c, &id)?;
            let settings = merge_store::get_settings(c, repo.id)?;
            let github = github_store::get(c, &id)?;
            Ok(Ctx { thread, repo, merge, last_done, settings, github })
        })
        .await
}

/// No live run and nothing queued or paused that would start later.
pub(super) async fn ensure_idle(db: &Db, agents: &AgentsState, thread_id: &str) -> AppResult<()> {
    if queries::is_busy(&agents.supervisor, db, thread_id).await? {
        return Err(AppError::Conflict("wait for the agent to finish first".into()));
    }
    Ok(())
}

fn worktree_dir(t: &Thread) -> AppResult<&Path> {
    let p = Path::new(&t.worktree_path);
    if p.is_dir() { Ok(p) } else { Err(AppError::invalid("the thread's worktree no longer exists")) }
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PrCreateOutcome {
    /// Set when a PR exists (new, adopted or already open).
    pub merge: Option<MergeInfo>,
    /// Non-empty when creation was blocked by uncommitted files.
    pub uncommitted: Vec<String>,
    pub message: String,
}

/// Write the body to a private temp file for `--body-file`.
async fn body_file(body: &str) -> AppResult<PathBuf> {
    let path = std::env::temp_dir().join(format!("dossier-pr-{}.md", uuid::Uuid::new_v4()));
    tokio::fs::write(&path, body).await?;
    Ok(path)
}

/// `gh pr create`; adopts the existing PR when gh says one already exists.
async fn gh_create(dir: &Path, slug: &str, base: &str, branch: &str, title: &str, body: &str, draft: bool) -> AppResult<(i64, String)> {
    let file = body_file(body).await?;
    let file_s = file.to_string_lossy().to_string();
    let mut args = vec![
        "pr".to_string(),
        "create".into(),
        "--repo".into(),
        slug.into(),
        "--base".into(),
        base.into(),
        "--head".into(),
        branch.into(),
        format!("--title={title}"),
        "--body-file".into(),
        file_s,
    ];
    if draft {
        args.push("--draft".into());
    }
    let res = exec("gh", dir, &args, GH_TIMEOUT).await;
    if let Err(e) = tokio::fs::remove_file(&file).await {
        log::warn!("agents: could not remove {}: {e}", file.display());
    }
    let out = res?;
    if let Some(found) = parse_pr_url(&out.stdout) {
        return Ok(found);
    }
    if out.stderr.contains("already exists") {
        if let Some(found) = parse_pr_url(&out.stderr) {
            return Ok(found);
        }
    }
    Err(AppError::External(describe_gh_error("pr create", &out.stderr)))
}

fn check_base(base: &str) -> AppResult<()> {
    let ok = !base.is_empty() && !base.starts_with('-') && base.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'));
    if ok { Ok(()) } else { Err(AppError::invalid(format!("{base} is not a usable default branch"))) }
}

/// Push the thread's branch and open a PR. Blocks (without error) when the
/// worktree has uncommitted files so the UI can offer "Ask agent to commit".
#[tauri::command]
#[specta::specta]
pub async fn agents_pr_create(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String) -> AppResult<PrCreateOutcome> {
    create_pr(&state.db, &agents, &thread_id, false).await
}

/// The PR creation behind `agents_pr_create`, shared with approved help
/// requests (which open drafts).
pub async fn create_pr(db: &Db, agents: &AgentsState, thread_id: &str, draft: bool) -> AppResult<PrCreateOutcome> {
    gh::check_thread_id(thread_id)?;
    ensure_idle(db, agents, thread_id).await?;
    let ctx = load(db, thread_id).await?;
    if let Some(m) = ctx.merge.clone().filter(|m| m.pr_number.is_some() && m.pr_state == "open") {
        return Ok(PrCreateOutcome { merge: Some(m), uncommitted: Vec::new(), message: "A pull request is already open.".into() });
    }
    let slug = gh::require_slug(ctx.repo.remote.as_deref())?;
    let adopted = ctx.github.pr_branch.as_deref();
    gh::check_thread_branch(&ctx.thread.branch, adopted, &ctx.repo.default_branch)?;
    check_base(&ctx.repo.default_branch)?;
    let title = pr_title(&ctx.thread.title)?;
    let dir = worktree_dir(&ctx.thread)?;
    let uncommitted = parse_porcelain(&git(dir, &["status", "--porcelain"]).await?);
    if !uncommitted.is_empty() {
        let message = format!("{} uncommitted file(s) in the worktree. Ask the agent to commit them first.", uncommitted.len());
        return Ok(PrCreateOutcome { merge: None, uncommitted, message });
    }
    let run_id = ctx.last_done.as_ref().map(|r| r.id).unwrap_or(0);
    let summary = git::summarise(dir, &ctx.repo.default_branch, run_id).await;
    if summary.commits.is_empty() {
        return Err(AppError::invalid(format!("the branch has no commits ahead of {}, so there is nothing to open", ctx.repo.default_branch)));
    }
    let body = pr_body(&PrBodyInput {
        final_answer: ctx.last_done.as_ref().and_then(|r| r.result_text.as_deref()),
        diff_stat: &summary.diff_stat,
        commits: &summary.commits,
        files_changed: summary.files_changed,
        insertions: summary.insertions,
        deletions: summary.deletions,
    });
    let body = issues::with_closes(&body, ctx.github.issue_number);
    gh::push_branch_for(dir, &ctx.thread.branch, adopted).await?;
    let (number, url) = gh_create(dir, &slug, &ctx.repo.default_branch, &ctx.thread.branch, &title, &body, draft).await?;
    let id = thread_id.to_string();
    let merge = db
        .call(move |c| {
            merge_store::set_pr(c, &id, number, &url)?;
            handoff::attach_pr(c, &id, number, &url)?;
            merge_store::get_merge(c, &id)
        })
        .await?;
    lifecycle::touched(&agents.app, db, thread_id).await;
    Ok(PrCreateOutcome { merge, uncommitted: Vec::new(), message: format!("Opened pull request #{number}.") })
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MergeOutcome {
    pub number: i64,
    pub worktree_removed: bool,
    /// Set when the merge succeeded but cleanup did not.
    pub warning: Option<String>,
}

/// Refuse to merge unless the latest checks pass (or the repo has no CI).
/// Checks pass for the head commit read here; that SHA is what gets merged.
/// The head is read first, so a push after it either shows up in the checks
/// or makes `--match-head-commit` refuse the merge.
async fn ensure_checks_pass(slug: &str, number: i64) -> AppResult<String> {
    let head = ci::github::pr_head_sha(slug, number).await?;
    let checks = ci::github::pr_checks(slug, number).await?;
    match ci_state(&checks) {
        CiState::Pass | CiState::None => Ok(head),
        CiState::Pending => Err(AppError::Conflict("checks are still running; merge once they pass".into())),
        CiState::Fail => Err(AppError::Conflict("checks are failing; fix them before merging".into())),
    }
}

const HEAD_CHANGED: &str = "The pull request changed after its checks passed. Review it again.";

/// `--repo` keeps gh from switching or deleting branches in a local checkout;
/// `--match-head-commit` makes GitHub refuse the merge if the head moved.
fn merge_args(number: i64, flag: &str, slug: &str, head_sha: &str) -> Vec<String> {
    let n = number.to_string();
    argv(&["pr", "merge", &n, flag, "--delete-branch", "--repo", slug, "--match-head-commit", head_sha])
}

/// GitHub's answer when the head no longer matches `--match-head-commit`.
fn is_head_changed(stderr: &str) -> bool {
    stderr.to_lowercase().contains("head branch was modified")
}

async fn merge_pr(dir: &Path, number: i64, flag: &str, slug: &str, head_sha: &str) -> AppResult<()> {
    let out = exec("gh", dir, &merge_args(number, flag, slug, head_sha), MERGE_TIMEOUT).await?;
    if out.ok() {
        Ok(())
    } else if is_head_changed(&out.stderr) {
        Err(AppError::Conflict(HEAD_CHANGED.into()))
    } else {
        Err(AppError::External(describe_gh_error("pr merge", &out.stderr)))
    }
}

async fn ensure_clean(t: &Thread) -> AppResult<()> {
    let dir = Path::new(&t.worktree_path);
    if !dir.is_dir() {
        return Ok(());
    }
    let status = git(dir, &["status", "--porcelain"]).await?;
    if status.trim().is_empty() {
        Ok(())
    } else {
        Err(AppError::Conflict("the worktree has uncommitted changes; commit or discard them before merging".into()))
    }
}

/// Remove the worktree (forced: squash and rebase merges leave the branch's own
/// commits off the base branch) and delete the local branch, unless it is a
/// "Work on PR" branch, which may be the owner's own.
async fn cleanup(repo: &Repo, t: &Thread, keep_branch: bool) -> AppResult<bool> {
    if !Path::new(&t.worktree_path).is_dir() {
        return Ok(false);
    }
    worktrees::remove(repo, &t.worktree_path, true).await?;
    if keep_branch {
        return Ok(true);
    }
    if let Err(e) = git(repos::repo_dir(repo), &["branch", "-D", &t.branch]).await {
        log::info!("agents: local branch {} not deleted: {e}", t.branch);
    }
    Ok(true)
}

/// `gh pr merge <n> --squash|--merge|--rebase --delete-branch`, then archive
/// the thread and remove its worktree. The UI confirms first.
#[tauri::command]
#[specta::specta]
pub async fn agents_pr_merge(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String) -> AppResult<MergeOutcome> {
    merge_thread(&state.db, &agents, &thread_id).await
}

/// The merge behind `agents_pr_merge`, shared with auto-merge
/// ("Merge when checks pass").
pub async fn merge_thread(db: &Db, agents: &AgentsState, thread_id: &str) -> AppResult<MergeOutcome> {
    gh::check_thread_id(thread_id)?;
    ensure_idle(db, agents, thread_id).await?;
    let ctx = load(db, thread_id).await?;
    let number = ctx
        .merge
        .as_ref()
        .filter(|m| m.pr_state == "open")
        .and_then(|m| m.pr_number)
        .ok_or_else(|| AppError::invalid("this thread has no open pull request"))?;
    let slug = gh::require_slug(ctx.repo.remote.as_deref())?;
    gh::check_thread_branch(&ctx.thread.branch, ctx.github.pr_branch.as_deref(), &ctx.repo.default_branch)?;
    let flag = ctx.settings.merge_method.flag();
    let main_dir = repos::repo_dir(&ctx.repo);
    ensure_clean(&ctx.thread).await?;
    let head_sha = ensure_checks_pass(&slug, number).await?;
    merge_pr(main_dir, number, flag, &slug, &head_sha).await?;
    lifecycle::merged(&agents.app, db, thread_id.to_string()).await?;
    super::checkpoints::forget_thread(db, main_dir, thread_id).await;
    db.call(|c| handoff::sync_missing(c)).await?;
    let adopted = ctx.github.pr_branch.as_deref() == Some(ctx.thread.branch.as_str());
    let (worktree_removed, warning) = match cleanup(&ctx.repo, &ctx.thread, adopted).await {
        Ok(removed) => (removed, None),
        Err(e) => (false, Some(format!("Merged, but the worktree was not removed: {e}"))),
    };
    Ok(MergeOutcome { number, worktree_removed, warning })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_branch_validation() {
        assert!(check_base("main").is_ok());
        assert!(check_base("release/2.1").is_ok());
        assert!(check_base("--force").is_err());
        assert!(check_base("").is_err());
        assert!(check_base("a b").is_err());
    }

    #[test]
    fn merge_pins_the_checked_head() {
        let sha = "0123456789abcdef0123456789abcdef01234567";
        let args = merge_args(42, "--squash", "o/r", sha);
        assert_eq!(args, argv(&["pr", "merge", "42", "--squash", "--delete-branch", "--repo", "o/r", "--match-head-commit", sha]));
    }

    #[test]
    fn head_changed_errors_are_recognised() {
        assert!(is_head_changed("GraphQL: Head branch was modified. Review and try the merge again. (mergePullRequest)"));
        assert!(!is_head_changed("GraphQL: Pull request is not mergeable"));
        assert!(!is_head_changed("unknown flag: --match-head-commit"));
    }
}
