//! Vercel preview links for agent branches, shown in Review. Vercel's GitHub
//! integration builds every pushed branch and records GitHub Deployments with
//! statuses whose `environment_url` is the preview; Dossier reads them through
//! `gh api` (argv only, validated slug and `dossier/…` branch), caches the
//! answer for 30 s per thread and never fails loudly: gh missing, signed out
//! or offline becomes a `reason` on the status. `agents_branch_push` is the
//! owner's explicit "Push branch for a preview" (never forced, never the
//! default branch, never opens a PR).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::State;

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;
use crate::core::AppState;

use super::gh::{self, argv};
use super::git::git;
use super::model::{Repo, Thread};
use super::preview_parse::{self as pp, PreviewState};
use super::store;
use super::AgentsState;

const TTL: Duration = Duration::from_secs(30);
/// Shorter while building so the UI's 15 s poll sees progress.
const BUILDING_TTL: Duration = Duration::from_secs(10);
const REPO_TTL: Duration = Duration::from_secs(600);
/// Cached statuses the thread list may show without refetching.
const LIST_MAX_AGE: Duration = Duration::from_secs(900);
const API_TIMEOUT: Duration = Duration::from_secs(20);

/// One thread's preview, as Review shows it.
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PreviewStatus {
    pub thread_id: String,
    /// The repository deploys on Vercel; the UI hides the row otherwise.
    pub available: bool,
    pub state: PreviewState,
    pub url: Option<String>,
    pub log_url: Option<String>,
    /// Commit the preview was built from.
    pub sha: Option<String>,
    /// The branch's current HEAD in the worktree.
    pub head_sha: Option<String>,
    /// False when the preview is older than the branch (stale).
    pub at_head: bool,
    /// The branch exists on `origin` (as this machine last saw it).
    pub pushed: bool,
    /// Local commits not on `origin` yet.
    pub ahead: i64,
    pub environment: Option<String>,
    /// When Vercel last reported on this deployment (RFC 3339).
    pub built_at: Option<String>,
    pub checked_at: String,
    /// A readable sentence when something could not be checked.
    pub reason: Option<String>,
}

impl PreviewStatus {
    fn empty(thread_id: &str) -> Self {
        Self {
            thread_id: thread_id.to_string(),
            available: false,
            state: PreviewState::None,
            url: None,
            log_url: None,
            sha: None,
            head_sha: None,
            at_head: false,
            pushed: false,
            ahead: 0,
            environment: None,
            built_at: None,
            checked_at: now_rfc3339(),
            reason: None,
        }
    }
}

type Cache<T> = Mutex<HashMap<String, (Instant, T)>>;

fn thread_cache() -> &'static Cache<PreviewStatus> {
    static C: OnceLock<Cache<PreviewStatus>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

fn repo_cache() -> &'static Cache<bool> {
    static C: OnceLock<Cache<bool>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cached<T: Clone>(cache: &Cache<T>, key: &str, ttl: Duration) -> Option<T> {
    let map = cache.lock().ok()?;
    map.get(key).filter(|(at, _)| at.elapsed() < ttl).map(|(_, v)| v.clone())
}

fn remember<T>(cache: &Cache<T>, key: &str, value: T) {
    if let Ok(mut map) = cache.lock() {
        map.insert(key.to_string(), (Instant::now(), value));
    }
}

fn forget(thread_id: &str) {
    if let Ok(mut map) = thread_cache().lock() {
        map.remove(thread_id);
    }
}

/// Local Vercel markers: a linked project or a `vercel.json`.
fn has_vercel_files(dir: &Path) -> bool {
    dir.join(".vercel").join("project.json").is_file() || dir.join("vercel.json").is_file()
}

async fn rev(dir: &Path, r: &str) -> Option<String> {
    git(dir, &["rev-parse", "--verify", "--quiet", r]).await.ok().map(|s| s.trim().to_string()).filter(|s| pp::is_sha(s))
}

/// (HEAD, origin's copy of the branch, local commits not on origin).
async fn branch_refs(dir: &Path, branch: &str) -> (Option<String>, Option<String>, i64) {
    let head = rev(dir, branch).await;
    let remote = rev(dir, &format!("refs/remotes/origin/{branch}")).await;
    let ahead = match (&head, &remote) {
        (Some(h), Some(r)) if h != r => git(dir, &["rev-list", "--count", &format!("{r}..{h}")])
            .await
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(0),
        _ => 0,
    };
    (head, remote, ahead)
}

async fn deployments(dir: &Path, slug: &str, git_ref: Option<&str>, per_page: u8) -> AppResult<Vec<pp::Deployment>> {
    let out = gh::gh(dir, &argv(&["api", &pp::deployments_path(slug, git_ref, per_page)]), API_TIMEOUT).await?;
    pp::parse_deployments(&out).ok_or_else(|| AppError::External("GitHub returned an unexpected deployments answer.".into()))
}

/// Does any recent deployment of the repository come from Vercel? Cached 10 min.
async fn repo_on_vercel(dir: &Path, slug: &str) -> AppResult<bool> {
    if let Some(v) = cached(repo_cache(), slug, REPO_TTL) {
        return Ok(v);
    }
    let found = deployments(dir, slug, None, 10).await?.iter().any(pp::is_vercel);
    remember(repo_cache(), slug, found);
    Ok(found)
}

/// Directory for git and gh: the worktree when it exists, else the checkout.
fn work_dir(thread: &Thread, repo: &Repo) -> PathBuf {
    let wt = Path::new(&thread.worktree_path);
    if wt.is_dir() { wt.to_path_buf() } else { PathBuf::from(&repo.path) }
}

/// Build a fresh status. Never errors: problems become `reason`.
async fn compute(thread: &Thread, repo: &Repo) -> PreviewStatus {
    let mut st = PreviewStatus::empty(&thread.id);
    let Some(slug) = gh::repo_slug(repo.remote.as_deref()) else {
        st.reason = Some("This repository has no GitHub remote.".into());
        return st;
    };
    if gh::check_branch(&thread.branch).is_err() || thread.branch == repo.default_branch {
        st.reason = Some("Previews are shown only for Dossier's own branches.".into());
        return st;
    }
    let dir = work_dir(thread, repo);
    let files = has_vercel_files(Path::new(&thread.worktree_path)) || has_vercel_files(Path::new(&repo.path));
    let (head, remote, ahead) = branch_refs(&dir, &thread.branch).await;
    st.pushed = remote.is_some();
    st.ahead = ahead;
    st.head_sha = head.clone();
    st.state = if st.pushed { PreviewState::None } else { PreviewState::NotPushed };

    let list = match find_deployments(&dir, &slug, &thread.branch, remote.as_deref()).await {
        Ok(l) => l,
        Err(e) => {
            st.available = files;
            st.reason = Some(e.to_string());
            return st;
        }
    };
    let picked = pp::pick_preview(&list).cloned();
    st.available = files || picked.is_some() || matches!(repo_on_vercel(&dir, &slug).await, Ok(true));
    if !st.available {
        return st;
    }
    let Some(dep) = picked else {
        if st.pushed {
            st.reason = Some("Vercel has not reported a deployment for this branch yet.".into());
        }
        return st;
    };
    fill_from_deployment(&mut st, &dir, &slug, &dep).await;
    st
}

/// Deployments for the branch name; when none, for the pushed commit.
async fn find_deployments(dir: &Path, slug: &str, branch: &str, remote: Option<&str>) -> AppResult<Vec<pp::Deployment>> {
    let by_branch = deployments(dir, slug, Some(branch), 5).await?;
    if by_branch.iter().any(pp::is_vercel) {
        return Ok(by_branch);
    }
    match remote.filter(|s| pp::is_sha(s)) {
        Some(sha) => deployments(dir, slug, Some(sha), 5).await,
        None => Ok(by_branch),
    }
}

async fn fill_from_deployment(st: &mut PreviewStatus, dir: &Path, slug: &str, dep: &pp::Deployment) {
    st.sha = Some(dep.sha.clone()).filter(|s| pp::is_sha(s));
    st.at_head = st.sha.is_some() && st.sha == st.head_sha;
    st.environment = Some(dep.environment.clone()).filter(|e| !e.is_empty());
    st.built_at = Some(dep.created_at.clone()).filter(|s| !s.is_empty());
    let out = gh::gh(dir, &argv(&["api", &pp::statuses_path(slug, dep.id)]), API_TIMEOUT).await;
    let status = match out.map(|s| pp::parse_newest_status(&s)) {
        Ok(Some(s)) => s,
        Ok(None) => {
            st.state = PreviewState::Building;
            st.reason = Some("GitHub returned an unexpected deployment status.".into());
            return;
        }
        Err(e) => {
            st.state = PreviewState::Building;
            st.reason = Some(e.to_string());
            return;
        }
    };
    st.state = pp::state_of(status.as_ref());
    if let Some(s) = status {
        st.url = pp::preview_url(&s);
        st.log_url = pp::log_url(&s);
        if !s.created_at.is_empty() {
            st.built_at = Some(s.created_at);
        }
    }
}

async fn load(db: &Db, thread_id: &str) -> AppResult<(Thread, Repo)> {
    let id = thread_id.to_string();
    db.call(move |c| {
            let thread = store::get_thread(c, &id)?;
            let repo = store::get_repo(c, thread.repo_id)?;
            Ok((thread, repo))
        })
        .await
}

/// The thread's Vercel preview. Cached for 30 s unless `force`.
#[tauri::command]
#[specta::specta]
pub async fn agents_preview_status(state: State<'_, AppState>, thread_id: String, force: Option<bool>) -> AppResult<PreviewStatus> {
    gh::check_thread_id(&thread_id)?;
    if !force.unwrap_or(false) {
        if let Some(hit) = cached(thread_cache(), &thread_id, TTL) {
            let fresh_enough = hit.state != PreviewState::Building || cached(thread_cache(), &thread_id, BUILDING_TTL).is_some();
            if fresh_enough {
                return Ok(hit);
            }
        }
    }
    fresh_status(&state.db, &thread_id).await
}

/// A fresh (uncached) status, remembered for the UI. Used by help requests
/// (`help::exec`) while they wait for a preview.
pub async fn fresh_status(db: &Db, thread_id: &str) -> AppResult<PreviewStatus> {
    let (thread, repo) = load(db, thread_id).await?;
    let fresh = compute(&thread, &repo).await;
    remember(thread_cache(), thread_id, fresh.clone());
    Ok(fresh)
}

/// Statuses already cached (no gh calls), for chips on the thread list.
#[tauri::command]
#[specta::specta]
pub async fn agents_preview_cached() -> AppResult<Vec<PreviewStatus>> {
    let map = thread_cache().lock().map_err(|_| AppError::Internal("preview cache lock poisoned".into()))?;
    Ok(map.values().filter(|(at, s)| at.elapsed() < LIST_MAX_AGE && s.available).map(|(_, s)| s.clone()).collect())
}

/// `git push -u origin dossier/<slug>` for the thread's branch, on the owner's
/// click. No force, never the default branch, no PR.
#[tauri::command]
#[specta::specta]
pub async fn agents_branch_push(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String) -> AppResult<String> {
    push_thread_branch(&state.db, &agents, &thread_id).await
}

/// The push behind `agents_branch_push`, shared with approved help requests:
/// refused while the agent runs, for the default branch, for anything but a
/// `dossier/…` branch or the PR branch a "Work on PR" thread adopted, and when there are no commits ahead of the default branch.
pub async fn push_thread_branch(db: &Db, agents: &AgentsState, thread_id: &str) -> AppResult<String> {
    gh::check_thread_id(thread_id)?;
    if agents.supervisor.live_run(thread_id).is_some() {
        return Err(AppError::Conflict("wait for the agent to finish first".into()));
    }
    let (thread, repo) = load(db, thread_id).await?;
    gh::require_slug(repo.remote.as_deref())?;
    let tid = thread_id.to_string();
    let adopted = db.call(move |c| super::github_store::pr_branch(c, &tid)).await?;
    gh::check_thread_branch(&thread.branch, adopted.as_deref(), &repo.default_branch)?;
    let base_ok = !repo.default_branch.is_empty()
        && !repo.default_branch.starts_with('-')
        && repo.default_branch.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'));
    if !base_ok {
        return Err(AppError::invalid(format!("{} is not a usable default branch", repo.default_branch)));
    }
    let dir = Path::new(&thread.worktree_path);
    if !dir.is_dir() {
        return Err(AppError::invalid("the thread's worktree no longer exists"));
    }
    let range = format!("{}..{}", repo.default_branch, thread.branch);
    let ahead: i64 = git(dir, &["rev-list", "--count", &range]).await?.trim().parse().unwrap_or(0);
    if ahead == 0 {
        return Err(AppError::invalid(format!("the branch has no commits ahead of {}, so there is nothing to preview", repo.default_branch)));
    }
    gh::push_branch_for(dir, &thread.branch, adopted.as_deref()).await?;
    forget(thread_id);
    super::lifecycle::touched(&agents.app, db, thread_id).await;
    Ok(format!("Pushed {}. Vercel usually starts a preview within a minute.", thread.branch))
}
