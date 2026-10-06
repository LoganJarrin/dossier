//! Run-level commands: transcript items, permission answers, review inbox, open in
//! editor, model routing preview and the usage guard (state, "Run anyway").

use rusqlite::params;
use serde::Serialize;
use serde_json::Value;
use tauri::State;

use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

use super::driver::DriverMsg;
use super::items_store::{self, ItemsPage};
use super::lifecycle;
use super::queries;
use super::routing::{self, ModelChoice, Route};
use super::usage_store::{self, now_epoch, UsageView};
use super::model::{Run, Summary, Thread};
use super::store;
use super::stream;
use super::AgentsState;

/// A page of a run's transcript items: the newest `limit` (1–1000) before
/// `before_ordinal` (from the end when None), oldest first. Tool results
/// come as a ~1 KB head; fetch the rest with `agents_item_result`.
#[tauri::command]
#[specta::specta]
pub async fn agents_items_page(state: State<'_, AppState>, run_id: i64, before_ordinal: Option<i64>, limit: u32) -> AppResult<ItemsPage> {
    state.db.read(move |c| items_store::page(c, run_id, before_ordinal, limit)).await
}

/// The stored tool result of one transcript item (capped to about 8 KB when stored).
#[tauri::command]
#[specta::specta]
pub async fn agents_item_result(state: State<'_, AppState>, run_id: i64, item_id: String) -> AppResult<String> {
    state.db.read(move |c| items_store::result(c, run_id, &item_id)).await
}

/// Answer a pending permission request. `updated_input` carries AskUserQuestion
/// answers (`{questions, answers}`) or an edited tool input.
#[tauri::command]
#[specta::specta]
pub async fn agents_permission_answer(
    state: State<'_, AppState>,
    agents: State<'_, AgentsState>,
    request_id: String,
    allow: bool,
    message: Option<String>,
    updated_input: Option<Value>,
) -> AppResult<()> {
    if message.as_ref().map(|m| m.len() > 2000).unwrap_or(false) {
        return Err(AppError::invalid("the message is too long"));
    }
    let (run_id, thread_id) = lifecycle::claim_permission(&state.db, request_id.clone(), allow, message.clone()).await?;
    let line = if allow {
        stream::control_allow(&request_id, updated_input)
    } else {
        stream::control_deny(&request_id, message.as_deref().unwrap_or("The owner declined this action."))
    };
    if !agents.supervisor.send(&thread_id, DriverMsg::Control(line)) {
        lifecycle::expire_permission(&state.db, request_id, "the agent is no longer running").await?;
        return Err(AppError::Conflict("the agent is no longer running".into()));
    }
    lifecycle::settle_permissions(&agents.app, &state.db, run_id).await
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ReviewItem {
    pub run: Run,
    pub thread: Thread,
    pub summary: Option<Summary>,
}

/// Finished runs (done, failed or cancelled) not yet marked reviewed, newest first.
#[tauri::command]
#[specta::specta]
pub async fn agents_review_inbox(state: State<'_, AppState>) -> AppResult<Vec<ReviewItem>> {
    state
        .db
        .call(|c| {
            let runs = queries::review_inbox(c, 100)?;
            let mut out = Vec::new();
            for run in runs {
                let thread = store::get_thread(c, &run.thread_id)?;
                let summary = store::load_summary(c, run.id)?;
                out.push(ReviewItem { run, thread, summary });
            }
            Ok(out)
        })
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_run_mark_reviewed(state: State<'_, AppState>, run_id: i64, reviewed: bool) -> AppResult<()> {
    state
        .db
        .call(move |c| {
            let n = c.execute("UPDATE agents_runs SET reviewed = ?2 WHERE id = ?1", params![run_id, reviewed as i64])?;
            if n == 0 { Err(AppError::not_found("run")) } else { Ok(()) }
        })
        .await
}

/// Open a worktree (or a file in one, with its worktree as the window) in
/// VS Code when `code` is on the PATH, otherwise reveal it in the file
/// manager through the opener plugin.
#[tauri::command]
#[specta::specta]
pub async fn agents_open_in_editor(agents: State<'_, AgentsState>, path: String) -> AppResult<String> {
    let p = std::path::Path::new(&path);
    let Some(home_wt) = dirs::home_dir().map(|h| h.join("worktrees")) else {
        return Err(AppError::invalid("Dossier only opens worktrees under ~/worktrees"));
    };
    let args = editor_args(p, &home_wt, p.is_dir(), p.is_file())?;
    let ok = tokio::process::Command::new("code")
        .args(&args)
        .env("PATH", crate::core::proc::augmented_path())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        return Ok("code".into());
    }
    use tauri_plugin_opener::OpenerExt;
    agents
        .app
        .opener()
        .reveal_item_in_dir(&path)
        .map_err(|e| AppError::External(format!("could not reveal {path}: {e}")))?;
    Ok("finder".into())
}

/// What `code` is given: the worktree folder, or for a file its worktree
/// (the first folder under ~/worktrees) and then the file.
fn editor_args(p: &std::path::Path, home_wt: &std::path::Path, is_dir: bool, is_file: bool) -> AppResult<Vec<std::path::PathBuf>> {
    if !is_dir && !is_file {
        return Err(AppError::invalid("that folder no longer exists"));
    }
    let rel = p
        .strip_prefix(home_wt)
        .ok()
        .filter(|r| r.components().all(|c| matches!(c, std::path::Component::Normal(_))))
        .ok_or_else(|| AppError::invalid("Dossier only opens worktrees under ~/worktrees"))?;
    let Some(first) = rel.components().next() else {
        return Err(AppError::invalid("Dossier only opens worktrees under ~/worktrees"));
    };
    if is_dir {
        return Ok(vec![p.to_path_buf()]);
    }
    let root = home_wt.join(first);
    if root == p {
        return Err(AppError::invalid("Dossier only opens worktrees under ~/worktrees"));
    }
    Ok(vec![root, p.to_path_buf()])
}

/// What Auto (or an explicit choice) would pick for this prompt, for the
/// composer's "Fable — looks like diagnosis" hint.
#[tauri::command]
#[specta::specta]
pub async fn agents_route_preview(choice: ModelChoice, prompt: String) -> AppResult<RoutePreview> {
    if prompt.len() > 60_000 {
        return Err(AppError::invalid("the prompt is too long (60k characters max)"));
    }
    let route = routing::route(choice, &prompt, None);
    Ok(RoutePreview { summary: route.summary(), route })
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RoutePreview {
    pub route: Route,
    pub summary: String,
}

/// Latest Claude usage state the CLI reported, for the status bar.
#[tauri::command]
#[specta::specta]
pub async fn agents_usage_get(state: State<'_, AppState>) -> AppResult<UsageView> {
    state.db.read(|c| usage_store::view(c, now_epoch())).await
}

/// Start a thread's held or paused run now, past the usage guard.
#[tauri::command]
#[specta::specta]
pub async fn agents_run_anyway(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String) -> AppResult<i64> {
    if thread_id.trim().is_empty() || thread_id.len() > 64 {
        return Err(AppError::invalid("that is not a thread id"));
    }
    let run_id = lifecycle::run_anyway(&agents.app, &state.db, thread_id).await?;
    agents.supervisor.enqueue();
    Ok(run_id)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::editor_args;

    #[test]
    fn editor_args_stay_under_worktrees() {
        let wt = Path::new("/Users/me/worktrees");
        assert_eq!(editor_args(Path::new("/Users/me/worktrees/app-x"), wt, true, false).unwrap(), vec![PathBuf::from("/Users/me/worktrees/app-x")]);
        assert_eq!(
            editor_args(Path::new("/Users/me/worktrees/app-x/src/main.rs"), wt, false, true).unwrap(),
            vec![PathBuf::from("/Users/me/worktrees/app-x"), PathBuf::from("/Users/me/worktrees/app-x/src/main.rs")],
            "a file opens with its worktree as the window"
        );
        assert!(editor_args(Path::new("/Users/me/worktrees/app-x/../../.ssh/id_rsa"), wt, false, true).is_err());
        assert!(editor_args(Path::new("/etc/hosts"), wt, false, true).is_err());
        assert!(editor_args(Path::new("/Users/me/worktrees/app-x/gone.rs"), wt, false, false).is_err());
    }
}
