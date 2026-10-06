//! Tauri commands for AI news sources, stories and the daily briefing.

use chrono::{Duration, Utc};
use tauri::{AppHandle, State};

use super::news::briefing::Briefing;
use super::news::cluster::normalize_url;
use super::news::feeds::NewsSource;
use super::news::research::{self, Research};
use super::news::registry::FeedKind;
use super::news::store::{self, NewsStory};
use super::sync::{self, emit_updated};
use crate::core::text::collapse_ws;
use crate::core::time::fmt_utc;
use crate::core::error::{AppError, AppResult};
use crate::core::time::parse_day;
use crate::core::AppState;

fn check_id(id: &str) -> AppResult<()> {
    if id.is_empty() || id.len() > 64 {
        return Err(AppError::invalid("Source id is missing or too long."));
    }
    Ok(())
}

/// Accept only absolute http(s) URLs for user-added feeds.
pub fn check_feed_url(url: &str) -> AppResult<String> {
    let u = reqwest::Url::parse(url.trim()).map_err(|_| AppError::invalid("That is not a valid URL."))?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() || url.len() > 2000 {
        return Err(AppError::invalid("Feeds must be http or https URLs."));
    }
    Ok(u.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_news_sources(state: State<'_, AppState>) -> AppResult<Vec<NewsSource>> {
    state.db.call(|c| store::list_sources(c)).await
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_news_source_set_enabled(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> AppResult<()> {
    check_id(&id)?;
    state.db.call(move |c| store::set_source_enabled(c, &id, enabled)).await?;
    emit_updated(&app, "news");
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_news_source_add(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    url: String,
    kind: FeedKind,
) -> AppResult<NewsSource> {
    let name = collapse_ws(&name);
    if name.is_empty() || name.chars().count() > 80 {
        return Err(AppError::invalid("Give the source a name of up to 80 characters."));
    }
    let url = check_feed_url(&url)?;
    let src = state.db.call(move |c| store::add_source(c, &name, &url, kind)).await?;
    emit_updated(&app, "news");
    Ok(src)
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_news_source_delete(app: AppHandle, state: State<'_, AppState>, id: String) -> AppResult<()> {
    check_id(&id)?;
    state.db.call(move |c| store::delete_source(c, &id)).await?;
    emit_updated(&app, "news");
    Ok(())
}

/// Fetch all enabled feeds now. Returns the number of new items.
#[tauri::command]
#[specta::specta]
pub async fn integrations_news_refresh(app: AppHandle, state: State<'_, AppState>) -> AppResult<usize> {
    let res = crate::core::jobs::guarded("news", crate::core::jobs::Mode::Wait, sync::refresh_news(&state.db)).await;
    emit_updated(&app, "news");
    Ok(res?.unwrap_or(0))
}

/// Clustered stories from the last `hours` (1–168), ranked.
#[tauri::command]
#[specta::specta]
pub async fn integrations_news_stories(state: State<'_, AppState>, hours: u32) -> AppResult<Vec<NewsStory>> {
    if !(1..=168).contains(&hours) {
        return Err(AppError::invalid("Hours must be between 1 and 168."));
    }
    let since = fmt_utc(Utc::now() - Duration::hours(i64::from(hours)));
    state.db.call(move |c| store::stories(c, &since)).await
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_news_briefing_generate(
    app: AppHandle,
    state: State<'_, AppState>,
    day: String,
) -> AppResult<Briefing> {
    parse_day(&day)?;
    let res = crate::core::jobs::guarded("news_briefing", crate::core::jobs::Mode::Wait, sync::generate_news_briefing(&state.db, &day)).await;
    emit_updated(&app, "news");
    res?.ok_or_else(|| AppError::Internal("briefing job was skipped".into()))
}

/// The cluster to research: `cluster_id` when given (briefings written since
/// research was added carry it), else the cluster of a story `url`.
async fn research_cluster(state: &AppState, cluster_id: Option<String>, url: Option<String>) -> AppResult<String> {
    if let Some(id) = cluster_id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        if id.len() > 64 {
            return Err(AppError::invalid("Story id is too long."));
        }
        return Ok(id);
    }
    let url = url
        .as_deref()
        .and_then(normalize_url)
        .ok_or_else(|| AppError::invalid("Give a story id or a story URL."))?;
    state
        .db
        .call(move |c| store::cluster_for_url(c, &url))
        .await?
        .ok_or_else(|| AppError::not_found("news story"))
}

/// Cached research for a story, if any.
#[tauri::command]
#[specta::specta]
pub async fn integrations_news_research_get(
    state: State<'_, AppState>,
    cluster_id: Option<String>,
    url: Option<String>,
) -> AppResult<Option<Research>> {
    let id = match research_cluster(&state, cluster_id, url).await {
        Ok(id) => id,
        Err(AppError::NotFound(_)) => return Ok(None),
        Err(e) => return Err(e),
    };
    state.db.call(move |c| research::cached(c, &id)).await
}

/// Research a story now (1–3 minutes; longer with web search) and cache it.
#[tauri::command]
#[specta::specta]
pub async fn integrations_news_research_run(
    state: State<'_, AppState>,
    cluster_id: Option<String>,
    url: Option<String>,
) -> AppResult<Research> {
    let id = research_cluster(&state, cluster_id, url).await?;
    research::run(&state.db, &id).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feed_urls_must_be_http() {
        assert!(check_feed_url("https://example.com/feed.xml").is_ok());
        assert!(check_feed_url("file:///etc/passwd").is_err());
        assert!(check_feed_url("javascript:alert(1)").is_err());
        assert!(check_feed_url("nope").is_err());
    }
}
