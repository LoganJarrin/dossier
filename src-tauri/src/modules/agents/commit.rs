//! The Commit button: Dossier (never the agent) commits everything in a
//! thread's worktree, tracked and untracked files that git does not ignore,
//! minus `.dossier/`. `agents_commit_draft` asks the model for a message
//! from the diff, read off a throwaway snapshot (`checkpoints::commit_worktree`)
//! so the worktree's index is untouched until the owner confirms;
//! `agents_commit_apply` commits the owner's edited message after the same
//! cleanup. Repository hooks are switched off for this commit: the agent can
//! edit them, and Dossier runs outside its sandbox.

use std::path::Path;
use std::time::Duration;

use serde::Serialize;
use tauri::State;

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::llm::LlmOptions;
use crate::core::llm_guard;
use crate::core::proc;
use crate::core::text::tail;
use crate::core::AppState;

use super::checkpoints;
use super::commit_msg;
use super::gh;
use super::git::{git, parse_porcelain};
use super::lifecycle;
use super::model::Thread;
use super::pr::ensure_idle;
use super::store;
use super::AgentsState;

const EXCLUDE_DOSSIER: &str = ":(exclude).dossier";
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
const COMMIT_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CommitDraft {
    pub message: String,
    pub files: Vec<String>,
    /// False when the model could not write one and `message` is a fallback.
    pub ai: bool,
    /// Why the model's message is missing, when it is.
    pub note: Option<String>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CommitOutcome {
    pub sha: String,
    pub subject: String,
}

async fn load(db: &Db, thread_id: &str) -> AppResult<Thread> {
    let id = thread_id.to_string();
    let t = db.call(move |c| store::get_thread(c, &id)).await?;
    if !Path::new(&t.worktree_path).is_dir() {
        return Err(AppError::invalid("the thread's worktree no longer exists"));
    }
    Ok(t)
}

/// Changed paths the commit would take (`.dossier/` left out).
async fn changed_files(dir: &Path) -> AppResult<Vec<String>> {
    let status = git(dir, &["status", "--porcelain", "--untracked-files=all"]).await?;
    Ok(parse_porcelain(&status).into_iter().filter(|p| !p.starts_with(".dossier/") && p != ".dossier").collect())
}

/// `git diff --stat` and the hunks between HEAD and the worktree as it is,
/// untracked files included, through a snapshot commit.
async fn worktree_diff(dir: &Path) -> AppResult<(String, String)> {
    let snap = checkpoints::commit_worktree(dir, "dossier commit draft").await?;
    let base = checkpoints::head(dir).await.unwrap_or_else(|| EMPTY_TREE.to_string());
    let stat = git(dir, &["diff", "--stat=100", "--no-color", &base, &snap]).await?;
    let patch = git(dir, &["diff", "--no-color", "--no-ext-diff", "-U2", &base, &snap]).await?;
    Ok((stat, patch))
}

/// The suggested message for the Commit dialog. The model's answer goes
/// through `commit_msg::clean`; without one the dialog still opens, with a
/// plain fallback and the reason.
#[tauri::command]
#[specta::specta]
pub async fn agents_commit_draft(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String) -> AppResult<CommitDraft> {
    gh::check_thread_id(&thread_id)?;
    ensure_idle(&state.db, &agents, &thread_id).await?;
    let thread = load(&state.db, &thread_id).await?;
    let dir = Path::new(&thread.worktree_path);
    let files = changed_files(dir).await?;
    if files.is_empty() {
        return Err(AppError::invalid("there is nothing to commit in the worktree"));
    }
    let (stat, patch) = worktree_diff(dir).await?;
    let user = commit_msg::facts(&thread.title, &commit_msg::diff_for_model(&stat, &patch, commit_msg::DIFF_BUDGET));
    let _guard = llm_guard::one_at_a_time("agents.commit_message").await;
    let opts = LlmOptions { max_tokens: 400, ..Default::default() };
    let key = format!("agents.commit:{thread_id}");
    let (message, ai, note) = match llm_guard::complete(&key, true, commit_msg::SYSTEM, &user, &opts, commit_msg::clean).await {
        Ok(Some(m)) => (m, true, None),
        Ok(None) => (commit_msg::fallback(&files), false, Some("The model returned no usable message.".to_string())),
        Err(e) => (commit_msg::fallback(&files), false, Some(format!("The model was unavailable: {e}"))),
    };
    Ok(CommitDraft { message, files, ai, note })
}

/// Commit everything in the worktree with `message` (cleaned again: a
/// conventional subject, no attribution lines).
#[tauri::command]
#[specta::specta]
pub async fn agents_commit_apply(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String, message: String) -> AppResult<CommitOutcome> {
    gh::check_thread_id(&thread_id)?;
    let message = commit_msg::clean(&message);
    if message.is_empty() {
        return Err(AppError::invalid("write a commit message first"));
    }
    ensure_idle(&state.db, &agents, &thread_id).await?;
    let thread = load(&state.db, &thread_id).await?;
    let dir = Path::new(&thread.worktree_path);
    git(dir, &["add", "-A", "--", ".", EXCLUDE_DOSSIER]).await?;
    let staged = proc::exec("git", dir, &["diff", "--cached", "--quiet"], super::git::GIT_TIMEOUT).await?;
    if staged.ok() {
        return Err(AppError::invalid("there is nothing to commit in the worktree"));
    }
    let args = ["-c", "core.hooksPath=/dev/null", "commit", "--no-verify", "--file=-"];
    let out = proc::exec_with("git", dir, &args, &[], Some(message.as_bytes()), COMMIT_TIMEOUT).await?;
    if !out.ok() {
        let why = if out.stderr.trim().is_empty() { out.stdout.as_str() } else { out.stderr.as_str() };
        return Err(AppError::External(format!("git commit failed: {}", tail(why.trim(), 400))));
    }
    let sha = git(dir, &["rev-parse", "--short", "HEAD"]).await?;
    lifecycle::touched(&agents.app, &state.db, &thread_id).await;
    let subject = message.lines().next().unwrap_or_default().to_string();
    Ok(CommitOutcome { sha: sha.trim().to_string(), subject })
}
