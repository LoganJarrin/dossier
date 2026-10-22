//! Rotation engine commands: rotate a stalled pattern, undo the latest
//! rotation, and list pattern statuses (annotated with what an undo restores).

use rusqlite::Connection;
use tauri::State;

use super::day;
use crate::core::error::AppResult;
use crate::core::AppState;
use crate::modules::workouts::calc::rotation::{pattern_statuses, PatternStatus};
use crate::modules::workouts::program::{self, ProgramOp};
use crate::modules::workouts::repo::{cache::load_cached, rotation};

/// Statuses on `date`, each carrying the lift its latest rotation came from.
fn statuses(c: &Connection, date: &str) -> AppResult<Vec<PatternStatus>> {
    let last = rotation::latest_all(c)?;
    Ok(pattern_statuses(&*load_cached(c)?, date)
        .into_iter()
        .map(|s| {
            let undo_to = last.iter().find(|r| r.pattern_id == s.id).map(|r| r.from_name.clone());
            PatternStatus { undo_to, ..s }
        })
        .collect())
}

/// Rotate a stalled pattern to the next lift in its pool, from today forward.
#[tauri::command]
#[specta::specta]
pub async fn workouts_rotate_pattern(
    state: State<'_, AppState>,
    today: String,
    pattern_id: String,
) -> AppResult<Vec<PatternStatus>> {
    state
        .db
        .call(move |c| {
            program::edit(c, &today, &ProgramOp::Rotate { pattern_id })?;
            statuses(c, &today)
        })
        .await
}

/// Undo the latest rotation of a pattern, from today forward.
#[tauri::command]
#[specta::specta]
pub async fn workouts_rotate_undo(
    state: State<'_, AppState>,
    today: String,
    pattern_id: String,
) -> AppResult<Vec<PatternStatus>> {
    state
        .db
        .call(move |c| {
            program::edit(c, &today, &ProgramOp::RotateUndo { pattern_id })?;
            statuses(c, &today)
        })
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_pattern_statuses(state: State<'_, AppState>, date: String) -> AppResult<Vec<PatternStatus>> {
    day(&date)?;
    state.db.call(move |c| statuses(c, &date)).await
}
