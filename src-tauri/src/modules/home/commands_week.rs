//! Tauri commands for the Weekly Review: the week's snapshot, its reflection
//! and the optional summary.

use chrono::{Local, NaiveDate};
use tauri::State;

use super::week::{self, WeekInput, WeekReview};
use crate::core::day::{fmt as day_key, WeekRange};
use super::week_reflection::{self as reflection, Reflection, ReflectionInput};
use crate::core::error::AppResult;
use crate::core::llm::LlmOptions;
use crate::core::llm_guard;
use crate::core::time::parse_day;
use crate::core::AppState;

/// `today` from the frontend when given (it owns the local date), else the clock.
fn today_or_now(today: Option<&str>) -> AppResult<NaiveDate> {
    match today {
        Some(t) => parse_day(t),
        None => Ok(Local::now().date_naive()),
    }
}

async fn assemble(state: &AppState, week_start: &str, today: Option<&str>) -> AppResult<WeekReview> {
    let input = WeekInput {
        range: WeekRange::containing(parse_day(week_start)?),
        today: today_or_now(today)?,
    };
    state.db.call(move |c| week::assemble(c, &input)).await
}

/// The review for the Monday–Sunday week holding `week_start` (any day of it).
/// Never fails because one source is missing or broken.
#[tauri::command]
#[specta::specta]
pub async fn home_week(state: State<'_, AppState>, week_start: String, today: Option<String>) -> AppResult<WeekReview> {
    assemble(&state, &week_start, today.as_deref()).await
}

/// Save the three reflection answers for the week holding `week_start`.
#[tauri::command]
#[specta::specta]
pub async fn home_week_reflection_set(
    state: State<'_, AppState>,
    week_start: String,
    input: ReflectionInput,
) -> AppResult<Reflection> {
    let monday = day_key(WeekRange::containing(parse_day(&week_start)?).monday);
    let input = input.validated()?;
    state.db.call(move |c| reflection::save(c, &monday, &input)).await
}

async fn load_reflection(state: &AppState, monday: String) -> AppResult<Reflection> {
    state.db.call(move |c| reflection::load(c, &monday)).await
}

/// The cached summary for the week, writing it once with `core::llm` when
/// missing. `refresh` rewrites it. Returns the reflection row it lives on.
#[tauri::command]
#[specta::specta]
pub async fn home_week_summarize(
    state: State<'_, AppState>,
    week_start: String,
    today: Option<String>,
    refresh: Option<bool>,
) -> AppResult<Reflection> {
    let monday = day_key(WeekRange::containing(parse_day(&week_start)?).monday);
    let refresh = refresh.unwrap_or(false);
    let today_day = match today.as_deref() {
        Some(t) => parse_day(t)?,
        None => chrono::Local::now().date_naive(),
    };
    let fresh = |r: &Reflection| r.summary.is_some() && reflection::summary_fresh(r.summary_at.as_deref(), &monday, today_day);
    let hit = load_reflection(&state, monday.clone()).await?;
    if fresh(&hit) && !refresh {
        return Ok(hit);
    }
    let _guard = llm_guard::one_at_a_time("home.week_summary").await;
    if !refresh {
        let again = load_reflection(&state, monday.clone()).await?;
        if fresh(&again) {
            return Ok(again);
        }
    }
    let review = assemble(&state, &monday, today.as_deref()).await?;
    let opts = LlmOptions { max_tokens: 300, ..Default::default() };
    let key = format!("week:{monday}");
    let facts = reflection::facts(&review);
    let Some(text) = llm_guard::complete(&key, refresh, reflection::SYSTEM, &facts, &opts, reflection::clean).await? else {
        return Ok(review.reflection);
    };
    state.db.call(move |c| reflection::store_summary(c, &monday, &text)).await
}
