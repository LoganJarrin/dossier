//! Read-only analytics commands (views are in `view::stats`).

use tauri::State;

use super::{day, key, number};
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;
use crate::modules::workouts::calc::dates;
use crate::modules::workouts::calc::gain::DEFAULT_GAIN_WEEKS;
use crate::modules::workouts::calc::review::{consistency, DayCell};
use crate::modules::workouts::repo::cache::load_cached;
use crate::modules::workouts::view::stats::{self, ExerciseHistory, GainView, HistoryRow, Overview, StrengthRow, WeekReview};

#[tauri::command]
#[specta::specta]
pub async fn workouts_strength(state: State<'_, AppState>, date: String) -> AppResult<Vec<StrengthRow>> {
    day(&date)?;
    state.db.call(move |c| Ok(stats::strength(&*load_cached(c)?, &date))).await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_exercise_history(
    state: State<'_, AppState>,
    exercise_key: String,
    date: String,
) -> AppResult<ExerciseHistory> {
    key(&exercise_key, "Exercise key")?;
    day(&date)?;
    state
        .db
        .call(move |c| stats::history_of(&*load_cached(c)?, &exercise_key, &date).ok_or_else(|| AppError::not_found("That exercise")))
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_week_review(state: State<'_, AppState>, end: String, weeks: Option<i64>) -> AppResult<WeekReview> {
    day(&end)?;
    let weeks = weeks.unwrap_or(12).clamp(1, 104);
    state.db.call(move |c| Ok(stats::week_review(&*load_cached(c)?, &end, weeks))).await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_consistency(
    state: State<'_, AppState>,
    from: String,
    to: String,
    today: String,
) -> AppResult<Vec<DayCell>> {
    day(&from)?;
    day(&to)?;
    day(&today)?;
    if dates::days_between(&from, &to) > 800 {
        return Err(AppError::invalid("The window is limited to 800 days"));
    }
    state.db.call(move |c| Ok(consistency(&*load_cached(c)?, &from, &to, &today))).await
}

/// Rolling gain estimate over the last `weeks` weeks (default 8).
#[tauri::command]
#[specta::specta]
pub async fn workouts_gain_estimate(state: State<'_, AppState>, today: String, weeks: Option<i64>) -> AppResult<GainView> {
    day(&today)?;
    let weeks = weeks.unwrap_or(DEFAULT_GAIN_WEEKS);
    number(weeks as f64, 1.0, 52.0, "The estimate window (weeks)")?;
    state.db.call(move |c| Ok(stats::gain(&*load_cached(c)?, &today, weeks))).await
}

/// Dates with activity on or after "training since", newest first.
#[tauri::command]
#[specta::specta]
pub async fn workouts_history_dates(state: State<'_, AppState>) -> AppResult<Vec<HistoryRow>> {
    state.db.call(|c| Ok(stats::history_dates(&*load_cached(c)?))).await
}

/// Compact data for the Home widgets.
#[tauri::command]
#[specta::specta]
pub async fn workouts_overview(state: State<'_, AppState>, today: String) -> AppResult<Overview> {
    day(&today)?;
    state.db.call(move |c| Ok(stats::overview(&*load_cached(c)?, &today))).await
}
