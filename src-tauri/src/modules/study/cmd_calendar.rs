//! Commands for the merged calendar (see `agenda.rs`).

use serde::Serialize;
use tauri::State;

use super::agenda::{self, AddResult, DayItems};
use super::calendar;
use super::store::ImportStatus;
use super::write::EntryIn;
use super::{guards, school_source};
use crate::core::day;
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

const MAX_RANGE_DAYS: i64 = 62;
const CLASS_TITLES_AHEAD_DAYS: i64 = 120;

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CalendarView {
    pub days: Vec<DayItems>,
    pub class_titles: Vec<String>,
    pub import: Option<ImportStatus>,
}

#[tauri::command]
#[specta::specta]
pub async fn study_calendar(state: State<'_, AppState>, from: String, to: String, today: String) -> AppResult<CalendarView> {
    let (f, t, today) = (guards::day(&from, "from")?, guards::day(&to, "to")?, guards::day(&today, "today")?);
    let span = day::days_between(f, t);
    if !(0..=MAX_RANGE_DAYS).contains(&span) {
        return Err(AppError::invalid(format!("a calendar range must be 1–{} days", MAX_RANGE_DAYS + 1)));
    }
    state
        .db
        .call(move |c| {
            // Past and upcoming: a synced calendar only reaches a week back.
            let (lo, hi) = (day::shift(today, -400), day::shift(today, CLASS_TITLES_AHEAD_DAYS));
            let year_events = school_source::events(c, &day::fmt(lo), &day::fmt(hi))?;
            Ok(CalendarView {
                days: agenda::day_items(c, f, t)?,
                class_titles: calendar::class_titles(&year_events, today),
                import: school_source::status(c, today)?,
            })
        })
        .await
}

/// A test for a tracked course becomes that course's assessment, so one real test
/// is one record and it shows on Courses too.
#[tauri::command]
#[specta::specta]
#[allow(clippy::too_many_arguments)]
pub async fn study_calendar_add(
    state: State<'_, AppState>,
    day: String,
    start: String,
    end: String,
    title: String,
    kind: String,
    class_name: String,
) -> AppResult<AddResult> {
    let entry = EntryIn { day, start, end, title, kind, class_name };
    state.db.call(move |c| agenda::add_entry(c, &entry)).await
}
