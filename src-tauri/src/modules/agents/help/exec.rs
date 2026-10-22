//! Carrying out an approved help request with the owner's credentials,
//! through the same helpers Review uses (`preview::push_thread_branch`,
//! `pr::create_pr`, `gh`, the local preview runner). Only validated fields
//! from the stored request are used; the agent's text never reaches a command.

use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use tauri::AppHandle;

use super::message::fence_github;
use crate::modules::agents::compose::{cap_head, cap_tail, MAX_OUTPUT};
use super::model::{Action, HelpRequest};
use super::validate::{check_api_path, check_run_id};
use crate::core::db::Db;
use crate::modules::agents::gh::{self, argv, GH_TIMEOUT};
use crate::modules::agents::local_preview::runner;
use crate::modules::agents::preview_parse::PreviewState;
use crate::modules::agents::{ci, pr, preview, store, AgentsState};

/// How long an approved request waits for the agent's turn to end.
const IDLE_WAIT: Duration = Duration::from_secs(15 * 60);
const PREVIEW_WAIT: Duration = Duration::from_secs(10 * 60);
const PREVIEW_POLL: Duration = Duration::from_secs(20);
/// Vercel may take a while to report a first deployment for a branch.
const VERCEL_GRACE: Duration = Duration::from_secs(120);

/// Outcome: (succeeded, text for the agent and the card).
pub type Outcome = (bool, String);

/// Actions that touch the branch wait until the agent's run has ended.
pub fn needs_idle(action: Action) -> bool {
    matches!(action, Action::PushBranch | Action::PreviewDeploy | Action::OpenPr)
}

pub async fn wait_idle(agents: &AgentsState, thread_id: &str, max: Duration) -> bool {
    let deadline = tokio::time::Instant::now() + max;
    loop {
        if agents.supervisor.live_run(thread_id).is_none() {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

pub async fn execute(app: &AppHandle, db: &Db, agents: &AgentsState, req: &HelpRequest) -> Outcome {
    let action = req.action;
    if needs_idle(action) && !wait_idle(agents, &req.thread_id, IDLE_WAIT).await {
        return (false, "the agent was still running 15 minutes after approval, so Dossier did not touch the branch. Finish your turn first, then ask again.".into());
    }
    let res = match action {
        Action::PushBranch => preview::push_thread_branch(db, agents, &req.thread_id).await.map_err(|e| e.to_string()),
        Action::PreviewDeploy => preview_deploy(db, agents, &req.thread_id).await,
        Action::OpenPr => open_pr(db, agents, &req.thread_id).await,
        Action::GithubRead => github_read(db, &req.thread_id, &req.params_json).await,
        Action::LocalPreview => local_preview(app, db, &req.thread_id).await,
        Action::Question | Action::Manual => Err("this request is answered by the owner, not run by Dossier".into()),
    };
    match res {
        Ok(text) => (true, text),
        Err(text) => (false, text),
    }
}

async fn preview_deploy(db: &Db, agents: &AgentsState, thread_id: &str) -> Result<String, String> {
    let pushed = match preview::push_thread_branch(db, agents, thread_id).await {
        Ok(m) => m,
        Err(e) => return Err(format!("the push failed: {e}")),
    };
    let start = tokio::time::Instant::now();
    loop {
        tokio::time::sleep(PREVIEW_POLL).await;
        let st = preview::fresh_status(db, thread_id).await.map_err(|e| e.to_string())?;
        let current = st.at_head || st.sha.is_none();
        match st.state {
            PreviewState::Ready if st.at_head => {
                let url = st.url.unwrap_or_else(|| "(Vercel reported no URL)".into());
                return Ok(format!("{pushed} The Vercel preview is ready: {url}"));
            }
            PreviewState::Failed if current => {
                let log = st.log_url.map(|l| format!(" Build log: {l}")).unwrap_or_default();
                return Err(format!("the Vercel build failed.{log} Ask for github_read on the deployment if you need details, or for a local_preview."));
            }
            _ => {}
        }
        if !st.available && start.elapsed() >= VERCEL_GRACE {
            return Err(format!(
                "{pushed} But this repository does not deploy on Vercel (no Vercel project or deployments found). Ask for a local_preview instead."
            ));
        }
        if start.elapsed() >= PREVIEW_WAIT {
            let why = st.reason.map(|r| format!(" ({r})")).unwrap_or_default();
            return Err(format!("{pushed} No ready preview after 10 minutes; Vercel's last state was {:?}{why}.", st.state));
        }
    }
}

async fn open_pr(db: &Db, agents: &AgentsState, thread_id: &str) -> Result<String, String> {
    let out = pr::create_pr(db, agents, thread_id, true).await.map_err(|e| e.to_string())?;
    if !out.uncommitted.is_empty() {
        let files = out.uncommitted.iter().take(20).cloned().collect::<Vec<_>>().join(", ");
        return Err(format!("{} Uncommitted: {files}. Commit them, then ask again.", out.message));
    }
    let url = out.merge.and_then(|m| m.pr_url).map(|u| format!(" {u}")).unwrap_or_default();
    Ok(format!("{}{url}", out.message))
}

async fn github_read(db: &Db, thread_id: &str, params_json: &str) -> Result<String, String> {
    let id = thread_id.to_string();
    let repo = db
        .call(move |c| {
            let t = store::get_thread(c, &id)?;
            store::get_repo(c, t.repo_id)
        })
        .await
        .map_err(|e| e.to_string())?;
    let slug = gh::repo_slug(repo.remote.as_deref()).ok_or("this repository has no GitHub remote")?;
    let params: Value = serde_json::from_str(params_json).map_err(|_| "the stored request is unreadable".to_string())?;
    if let Some(path) = params["api_path"].as_str() {
        // Re-checked here: only an allowlisted GET on this repository runs.
        let path = check_api_path(path, &slug)?;
        let out = gh::gh(Path::new("/"), &argv(&["api", "--method", "GET", &path]), GH_TIMEOUT).await.map_err(|e| e.to_string())?;
        return Ok(fence_github(&cap_head(&out, MAX_OUTPUT)));
    }
    let run_id = check_run_id(&params["run_id"])?;
    let log = ci::github::failed_log(&slug, run_id).await.map_err(|e| e.to_string())?;
    Ok(fence_github(&cap_tail(&log, MAX_OUTPUT)))
}

async fn local_preview(app: &AppHandle, db: &Db, thread_id: &str) -> Result<String, String> {
    let url = runner::start_and_wait(app, db, thread_id).await?;
    Ok(format!(
        "The dev server is running at {url}, started by Dossier from this worktree outside the sandbox. The owner can open it; \
         it keeps running until it is stopped in Review or another local preview starts."
    ))
}
