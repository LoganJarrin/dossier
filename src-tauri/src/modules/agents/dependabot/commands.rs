//! `agents_dependabot_*` commands behind Settings → Dependabot.

use tauri::{AppHandle, State};

use super::engine;
use super::model::DependabotStatus;
use crate::core::error::AppResult;
use crate::core::AppState;

/// Last run, next due time and whether a run is going on.
#[tauri::command]
#[specta::specta]
pub async fn agents_dependabot_status(state: State<'_, AppState>) -> AppResult<DependabotStatus> {
    engine::status(&state.db).await
}

/// Run the check now, whatever the schedule, and return the new status.
#[tauri::command]
#[specta::specta]
pub async fn agents_dependabot_check_now(app: AppHandle, state: State<'_, AppState>) -> AppResult<DependabotStatus> {
    engine::check_now(&app, &state.db).await?;
    engine::status(&state.db).await
}
