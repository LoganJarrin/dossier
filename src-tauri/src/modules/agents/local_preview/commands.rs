//! `agents_local_preview_*`: Review's "Run locally", its status and Stop.

use tauri::{AppHandle, State};

use super::runner::{self, LocalPreviewStatus};
use crate::core::error::AppResult;
use crate::core::AppState;

/// The current (or last) local preview, with its output tail.
#[tauri::command]
#[specta::specta]
pub async fn agents_local_preview_status() -> AppResult<LocalPreviewStatus> {
    Ok(runner::status())
}

/// Start the thread's dev server, stopping any other local preview first.
#[tauri::command]
#[specta::specta]
pub async fn agents_local_preview_start(app: AppHandle, state: State<'_, AppState>, thread_id: String) -> AppResult<LocalPreviewStatus> {
    let (_, st) = runner::start(&app, &state.db, &thread_id).await?;
    Ok(st)
}

#[tauri::command]
#[specta::specta]
pub async fn agents_local_preview_stop(app: AppHandle) -> AppResult<LocalPreviewStatus> {
    Ok(runner::stop_and_emit(&app))
}
