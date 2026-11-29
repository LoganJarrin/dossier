//! `agents_schedule*` commands behind Settings → Agents → Scheduled prompts.

use tauri::State;

use super::model::{ScheduleInput, ScheduleView};
use super::{engine, service};
use crate::core::error::AppResult;
use crate::core::AppState;
use crate::modules::agents::AgentsState;

/// Every scheduled prompt with its next run and last outcome.
#[tauri::command]
#[specta::specta]
pub async fn agents_schedules_list(state: State<'_, AppState>) -> AppResult<Vec<ScheduleView>> {
    service::list(&state.db).await
}

/// Create (no id) or edit a scheduled prompt; the next run is worked out from now.
#[tauri::command]
#[specta::specta]
pub async fn agents_schedule_save(state: State<'_, AppState>, input: ScheduleInput) -> AppResult<ScheduleView> {
    service::save(&state.db, input).await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_schedule_set_enabled(state: State<'_, AppState>, id: i64, enabled: bool) -> AppResult<ScheduleView> {
    service::set_enabled(&state.db, id, enabled).await
}

/// Delete a scheduled prompt; its threads stay in Agents.
#[tauri::command]
#[specta::specta]
pub async fn agents_schedule_delete(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    service::delete(&state.db, id).await
}

/// Run a scheduled prompt once now, queued like any run.
#[tauri::command]
#[specta::specta]
pub async fn agents_schedule_run_now(state: State<'_, AppState>, agents: State<'_, AgentsState>, id: i64) -> AppResult<ScheduleView> {
    engine::run_now(&agents.app, &state.db, id).await
}
