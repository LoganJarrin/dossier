//! Day logger commands: the resolved day, sets, per-exercise state, swaps, flags.

use tauri::State;

use super::{day, key, text};
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;
use crate::modules::workouts::calc::dates;
use crate::modules::workouts::log;
use crate::modules::workouts::model::{HabitStatus, SetEntry};
use crate::modules::workouts::program::{self, ProgramOp};
use crate::modules::workouts::repo::logs::{self, ExField};
use crate::modules::workouts::view::day::DayView;

#[tauri::command]
#[specta::specta]
pub async fn workouts_get_day(state: State<'_, AppState>, date: String, today: String) -> AppResult<DayView> {
    day(&date)?;
    day(&today)?;
    state.db.call(move |c| crate::modules::workouts::view::day::load(c, &date, &today)).await
}

/// The set count comes from the program, not the screen (see `workouts::log`).
#[tauri::command]
#[specta::specta]
pub async fn workouts_log_set(
    state: State<'_, AppState>,
    date: String,
    exercise_key: String,
    index: i64,
    weight: Option<f64>,
    reps: Option<i64>,
    skipped: bool,
) -> AppResult<()> {
    let entry = SetEntry { weight, reps, skipped };
    state.db.call(move |c| log::log_set(c, &date, &exercise_key, index, &entry)).await
}

/// progress "fill from <date>": copy every set of the last session that had reps.
#[tauri::command]
#[specta::specta]
pub async fn workouts_fill_from_last(
    state: State<'_, AppState>,
    date: String,
    exercise_key: String,
    set_count: i64,
) -> AppResult<i64> {
    state.db.call(move |c| log::fill_from_last(c, &date, &exercise_key, set_count)).await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_set_exercise_skip(
    state: State<'_, AppState>,
    date: String,
    exercise_key: String,
    skipped: bool,
) -> AppResult<()> {
    day(&date)?;
    key(&exercise_key, "Exercise key")?;
    state
        .db
        .call(move |c| logs::put_ex_field(c, &date, &exercise_key, ExField::Skipped, "", skipped))
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_set_exercise_note(
    state: State<'_, AppState>,
    date: String,
    exercise_key: String,
    note: String,
) -> AppResult<()> {
    day(&date)?;
    key(&exercise_key, "Exercise key")?;
    text(&note, 1000, "A note")?;
    state.db.call(move |c| logs::put_ex_field(c, &date, &exercise_key, ExField::Note, &note, false)).await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_set_exercise_variant(
    state: State<'_, AppState>,
    date: String,
    exercise_key: String,
    variant: String,
) -> AppResult<()> {
    day(&date)?;
    key(&exercise_key, "Exercise key")?;
    text(&variant, 120, "A variant")?;
    state
        .db
        .call(move |c| logs::put_ex_field(c, &date, &exercise_key, ExField::Variant, &variant, false))
        .await
}

/// scope "day": swap only `date`; "future": rename in the program from today on;
/// "reset": clear the day swap and any persistent swap.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
#[specta::specta]
pub async fn workouts_swap_exercise(
    state: State<'_, AppState>,
    date: String,
    today: String,
    day_id: String,
    exercise_key: String,
    scope: String,
    name: String,
) -> AppResult<()> {
    day(&date)?;
    day(&today)?;
    key(&day_id, "Day id")?;
    key(&exercise_key, "Exercise key")?;
    let name = name.trim().to_string();
    text(&name, 120, "An exercise name")?;
    state
        .db
        .call(move |c| match scope.as_str() {
            "day" => logs::put_ex_field(c, &date, &exercise_key, ExField::Swap, &name, false),
            "future" => program::edit(c, &today, &ProgramOp::SwapFuture { day_id, ex_key: exercise_key, name, date }),
            "reset" => {
                let tx = c.transaction()?;
                logs::put_ex_field(&tx, &date, &exercise_key, ExField::Swap, "", false)?;
                logs::put_swap(&tx, &exercise_key, None)?;
                tx.commit()?;
                crate::modules::workouts::repo::cache::mark_changed();
                Ok(())
            }
            _ => Err(AppError::invalid("Swap scope must be day, future or reset")),
        })
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_set_day_flags(
    state: State<'_, AppState>,
    date: String,
    vacation: Option<bool>,
    notes: Option<String>,
) -> AppResult<()> {
    day(&date)?;
    if let Some(n) = &notes {
        text(n, 4000, "Day notes")?;
    }
    state
        .db
        .call(move |c| {
            if let Some(v) = vacation {
                logs::set_vacation(c, &date, v)?;
            }
            if let Some(n) = notes {
                logs::set_notes(c, &date, &n)?;
            }
            Ok(())
        })
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_set_vacation_range(
    state: State<'_, AppState>,
    from: String,
    to: String,
    value: bool,
) -> AppResult<i64> {
    day(&from)?;
    day(&to)?;
    let (lo, hi) = if from <= to { (from, to) } else { (to, from) };
    state
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let days = dates::range(&lo, &hi, 400);
            for d in &days {
                logs::set_vacation(&tx, d, value)?;
            }
            tx.commit()?;
            crate::modules::workouts::repo::cache::mark_changed();
            Ok(days.len() as i64)
        })
        .await
}

/// status: "done" | "skipped" | null (clear).
#[tauri::command]
#[specta::specta]
pub async fn workouts_set_habit(
    state: State<'_, AppState>,
    date: String,
    habit_id: String,
    status: Option<String>,
) -> AppResult<()> {
    day(&date)?;
    key(&habit_id, "Habit id")?;
    let status = match status.as_deref() {
        None => None,
        Some(s) => Some(HabitStatus::parse(s).ok_or_else(|| AppError::invalid("Habit status must be done or skipped"))?),
    };
    state.db.call(move |c| logs::put_habit(c, &habit_id, &date, status)).await
}
