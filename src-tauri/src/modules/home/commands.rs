//! Tauri commands for Home: the brief, its focus line, and ⌘K search.

use chrono::{Local, Timelike, Utc};
use tauri::State;

use super::brief::{self, Brief, BriefInput};
use super::focus::{self, FocusLine};
use super::search::{self, SearchResults, DEFAULT_CAP};
use super::settings;
use crate::core::error::AppResult;
use crate::core::llm::LlmOptions;
use crate::core::llm_guard;
use crate::core::time::parse_day;
use crate::core::AppState;

async fn assemble(state: &AppState, today: &str) -> AppResult<Brief> {
    let day = parse_day(today)?;
    let input = BriefInput { today: day, hour: Local::now().hour() };
    state.db.read(move |c| brief::assemble(c, &input)).await
}

/// Today's brief. Never fails because one source is missing or broken: such
/// sections carry a hint instead.
#[tauri::command]
#[specta::specta]
pub async fn home_brief(state: State<'_, AppState>, today: String) -> AppResult<Brief> {
    assemble(&state, &today).await
}

/// The cached focus line for `today`, generating it once when the setting is
/// on. Returns `None` when the feature is off. `refresh` regenerates.
#[tauri::command]
#[specta::specta]
pub async fn home_focus(state: State<'_, AppState>, today: String, refresh: Option<bool>) -> AppResult<Option<FocusLine>> {
    let day = parse_day(&today)?;
    let refresh = refresh.unwrap_or(false);
    let key = day.format("%Y-%m-%d").to_string();
    let k = key.clone();
    let (enabled, hit) = state.db.call(move |c| Ok((settings::load(c)?.focus, focus::cached(c, &k)?))).await?;
    if !enabled {
        return Ok(None);
    }
    if hit.is_some() && !refresh {
        return Ok(hit);
    }
    let _guard = llm_guard::one_at_a_time("home.focus").await;
    if !refresh {
        let k = key.clone();
        if let Some(line) = state.db.call(move |c| focus::cached(c, &k)).await? {
            return Ok(Some(line));
        }
    }
    let b = assemble(&state, &today).await?;
    let facts = focus::facts(&b, &day.format("%A").to_string());
    let opts = LlmOptions { max_tokens: 120, ..Default::default() };
    let Some(text) = llm_guard::complete(&format!("focus:{key}"), refresh, focus::SYSTEM, &facts, &opts, focus::clean).await? else {
        return Ok(None);
    };
    let line = FocusLine { day: key, text };
    let saved = line.clone();
    state.db.call(move |c| focus::store(c, &saved)).await?;
    Ok(Some(line))
}

/// Grouped results across modules. `limit` caps each source (default 5).
#[tauri::command]
#[specta::specta]
pub async fn home_search(state: State<'_, AppState>, query: String, limit: Option<u32>) -> AppResult<SearchResults> {
    search::normalise_query(&query)?;
    let cap = limit.unwrap_or(DEFAULT_CAP);
    let now = Utc::now();
    state.db.call(move |c| search::search(c, &query, cap, now)).await
}
