//! `agents_help_*`: the owner's side of help requests (the "Needs you" list,
//! Approve / Decline / Answer / Done). A thread's own requests come with
//! its view (`agents_thread_view`).

use tauri::{AppHandle, State};

use super::engine;
use super::model::HelpRequest;
use super::store;
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

fn check_id(id: i64) -> AppResult<()> {
    if id > 0 { Ok(()) } else { Err(AppError::invalid("that is not a help request")) }
}

/// Requests waiting for the owner, across threads.
#[tauri::command]
#[specta::specta]
pub async fn agents_help_list(state: State<'_, AppState>) -> AppResult<Vec<HelpRequest>> {
    state.db.call(|c| store::list_pending(c)).await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_help_approve(app: AppHandle, state: State<'_, AppState>, id: i64) -> AppResult<HelpRequest> {
    check_id(id)?;
    engine::approve(&app, &state.db, id).await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_help_decline(app: AppHandle, state: State<'_, AppState>, id: i64, note: Option<String>) -> AppResult<HelpRequest> {
    check_id(id)?;
    engine::decline(&app, &state.db, id, note).await
}

/// Answer a question, or mark a manual step done (with an optional note).
#[tauri::command]
#[specta::specta]
pub async fn agents_help_answer(app: AppHandle, state: State<'_, AppState>, id: i64, text: Option<String>) -> AppResult<HelpRequest> {
    check_id(id)?;
    engine::answer(&app, &state.db, id, text).await
}
