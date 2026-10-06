//! Today and week commands (views are in `summary.rs`; a day's writes are `cmd_edit::DayOp`).

use tauri::State;

use super::guards;
use crate::core::error::AppResult;
use crate::core::AppState;

use super::summary::{self, TodayView, WeekView};

#[tauri::command]
#[specta::specta]
pub async fn study_today(state: State<'_, AppState>, today: String) -> AppResult<TodayView> {
    let d = guards::day(&today, "today")?;
    state.db.call(move |c| summary::today_view(c, d)).await
}

#[tauri::command]
#[specta::specta]
pub async fn study_week(state: State<'_, AppState>, monday: String) -> AppResult<WeekView> {
    let d = guards::day(&monday, "monday")?;
    state.db.call(move |c| summary::week_view(c, d)).await
}
