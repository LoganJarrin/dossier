//! `agents_ci_watch_*` commands behind Settings → CI failures. The on/off
//! switch is the `agents.ciWatch.enabled` setting, written by the core
//! `settings_set` command.

use tauri::{AppHandle, State};

use super::engine;
use super::model::CiWatchStatus;
use crate::core::error::AppResult;
use crate::core::AppState;

/// Whether the watch is on, the last check and the failures recently sent.
#[tauri::command]
#[specta::specta]
pub async fn agents_ci_watch_status(state: State<'_, AppState>) -> AppResult<CiWatchStatus> {
    engine::status(&state.db).await
}

/// Check every registered repository now and return the new status.
#[tauri::command]
#[specta::specta]
pub async fn agents_ci_watch_check_now(app: AppHandle, state: State<'_, AppState>) -> AppResult<CiWatchStatus> {
    engine::check_now(&app, &state.db).await?;
    engine::status(&state.db).await
}
