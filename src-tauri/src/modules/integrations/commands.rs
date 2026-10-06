//! Tauri commands for Google accounts, calendars, mail, Cal.com and status.
//! News commands live in `commands_news.rs`.

use serde::Serialize;
use tauri::{AppHandle, State};

use super::accounts::{self, AccountPatch, GoogleAccount};
use super::google::connect;
use super::calendars::{self, CalendarInfo, VisibleEvent};
use super::digest::MailDigest;
use super::digests::{self, Kind};
use super::news::briefing::Briefing;
use super::sync::{self, emit_updated};
use crate::core::jobs::JobStatus;
use crate::core::time::parse_instant_arg;
use crate::core::validate::is_hex_color;
use super::{calcom, digest};
use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::time::parse_day;
use crate::core::AppState;

const MAX_RANGE_DAYS: i64 = 62;

fn check_email(email: &str) -> AppResult<()> {
    if !crate::core::validate::is_email(email) {
        return Err(AppError::invalid("That is not a valid account email."));
    }
    Ok(())
}

fn check_color(color: &Option<String>) -> AppResult<()> {
    match color {
        Some(c) if !is_hex_color(c) => Err(AppError::invalid("Colours must look like #3b82f6.")),
        _ => Ok(()),
    }
}

/// Run calendar + mail sync in the background after account changes.
fn spawn_sync(app: &AppHandle, db: &Db, mail: bool) {
    let (app, db) = (app.clone(), db.clone());
    tauri::async_runtime::spawn(async move {
        if let Err(e) = crate::core::jobs::guarded("calendar", crate::core::jobs::Mode::Wait, sync::sync_calendars(&db)).await {
            log::warn!("calendar sync failed: {e}");
        }
        emit_updated(&app, "calendar");
        if mail {
            if let Err(e) = crate::core::jobs::guarded("mail", crate::core::jobs::Mode::Wait, sync::sync_mail(&db)).await {
                log::warn!("mail sync failed: {e}");
            }
            emit_updated(&app, "mail");
        }
    });
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationsStatus {
    pub jobs: Vec<JobStatus>,
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_status() -> AppResult<IntegrationsStatus> {
    Ok(IntegrationsStatus { jobs: crate::core::jobs::statuses(&sync::KINDS) })
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_google_accounts(state: State<'_, AppState>) -> AppResult<Vec<GoogleAccount>> {
    state.db.read(|c| accounts::store::list_accounts(c)).await
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_google_connect(
    app: AppHandle,
    state: State<'_, AppState>,
    login_hint: Option<String>,
    open_browser: Option<bool>,
) -> AppResult<GoogleAccount> {
    let login_hint = login_hint.map(|h| h.trim().to_lowercase()).filter(|h| !h.is_empty());
    if let Some(h) = &login_hint {
        check_email(h)?;
    }
    let account = accounts::connect(&app, &state.db, login_hint, open_browser.unwrap_or(true)).await?;
    emit_updated(&app, "accounts");
    spawn_sync(&app, &state.db, true);
    Ok(account)
}

/// Whether a Google sign-in is waiting for the browser, so any screen can show
/// it and offer Cancel, not just the one that started it.
#[tauri::command]
#[specta::specta]
pub async fn integrations_google_connect_waiting() -> AppResult<bool> {
    Ok(connect::waiting())
}

/// End a Google sign-in that is still waiting for the browser. True when one was.
#[tauri::command]
#[specta::specta]
pub async fn integrations_google_connect_cancel() -> AppResult<bool> {
    Ok(connect::cancel())
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_google_disconnect(app: AppHandle, state: State<'_, AppState>, email: String) -> AppResult<()> {
    check_email(&email)?;
    accounts::disconnect(&state.db, &email).await?;
    emit_updated(&app, "accounts");
    emit_updated(&app, "calendar");
    emit_updated(&app, "mail");
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_google_update_account(
    app: AppHandle,
    state: State<'_, AppState>,
    email: String,
    color: Option<String>,
    calendar_enabled: Option<bool>,
    mail_enabled: Option<bool>,
    mail_ai_enabled: Option<bool>,
) -> AppResult<GoogleAccount> {
    check_email(&email)?;
    check_color(&color)?;
    let turned_on = calendar_enabled == Some(true) || mail_enabled == Some(true);
    let patch = AccountPatch { color, calendar_enabled, mail_enabled, mail_ai_enabled };
    let e = email.clone();
    let account = state
        .db
        .call(move |c| {
            if accounts::store::update_account(c, &e, &patch)? == 0 {
                return Err(AppError::not_found("account"));
            }
            accounts::store::get_account(c, &e)?.ok_or_else(|| AppError::not_found("account"))
        })
        .await?;
    emit_updated(&app, "accounts");
    emit_updated(&app, "calendar");
    if turned_on {
        spawn_sync(&app, &state.db, mail_enabled == Some(true));
    }
    Ok(account)
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_calendars(state: State<'_, AppState>) -> AppResult<Vec<CalendarInfo>> {
    state.db.read(|c| calendars::store::list_calendars(c)).await
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_calendar_update(
    app: AppHandle,
    state: State<'_, AppState>,
    account: String,
    calendar_id: String,
    visible: Option<bool>,
    color: Option<String>,
) -> AppResult<()> {
    if !calendars::is_calendar_account(&account) {
        return Err(AppError::invalid("That is not a valid account email."));
    }
    check_color(&color)?;
    if calendar_id.is_empty() || calendar_id.len() > 512 {
        return Err(AppError::invalid("Calendar id is missing or too long."));
    }
    let n = state
        .db
        .call(move |c| calendars::store::update_calendar(c, &account, &calendar_id, visible, color.as_deref()))
        .await?;
    if n == 0 {
        return Err(AppError::not_found("calendar"));
    }
    emit_updated(&app, "calendar");
    if visible == Some(true) {
        spawn_sync(&app, &state.db, false);
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_calendar_sync(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    let res = crate::core::jobs::guarded("calendar", crate::core::jobs::Mode::Wait, sync::sync_calendars(&state.db)).await;
    // A manual refresh covers iCal subscriptions too.
    let ics = crate::core::jobs::guarded("ics", crate::core::jobs::Mode::Wait, super::ics::sync::sync_all(&state.db)).await;
    emit_updated(&app, "calendar");
    res?;
    ics.map(|_| ())
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_events(state: State<'_, AppState>, from: String, to: String) -> AppResult<Vec<VisibleEvent>> {
    let (f, t) = (parse_instant_arg(&from, "from")?, parse_instant_arg(&to, "to")?);
    if t <= f || (t - f).num_days() > MAX_RANGE_DAYS {
        return Err(AppError::invalid("The range must be positive and at most 62 days."));
    }
    let (f, t) = (crate::core::time::fmt_utc(f), crate::core::time::fmt_utc(t));
    state.db.read(move |c| calendars::store::visible_events(c, &f, &t)).await
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_mail_sync(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    let res = crate::core::jobs::guarded("mail", crate::core::jobs::Mode::Wait, sync::sync_mail(&state.db)).await;
    emit_updated(&app, "mail");
    res.map(|_| ())
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_mail_digest_generate(
    app: AppHandle,
    state: State<'_, AppState>,
    day: String,
) -> AppResult<digest::MailDigest> {
    parse_day(&day)?;
    let res = crate::core::jobs::guarded("mail_digest", crate::core::jobs::Mode::Wait, sync::generate_mail_digest(&state.db, &day)).await;
    emit_updated(&app, "mail");
    res?.ok_or_else(|| AppError::Internal("digest job was skipped".into()))
}

/// A stored digest and the day it was written for.
#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StoredDigest<T> {
    pub day: String,
    pub data: T,
}

fn latest_digest<T: serde::de::DeserializeOwned>(c: &rusqlite::Connection, kind: Kind, day: &str) -> AppResult<Option<StoredDigest<T>>> {
    digests::latest(c, kind, day)?
        .map(|(day, json)| -> AppResult<StoredDigest<T>> { Ok(StoredDigest { day, data: serde_json::from_str(&json)? }) })
        .transpose()
}

/// Latest mail digest on or before `day`.
#[tauri::command]
#[specta::specta]
pub async fn integrations_mail_digest_get(state: State<'_, AppState>, day: String) -> AppResult<Option<StoredDigest<MailDigest>>> {
    parse_day(&day)?;
    state.db.call(move |c| latest_digest(c, Kind::Mail, &day)).await
}

/// Latest AI news briefing on or before `day`.
#[tauri::command]
#[specta::specta]
pub async fn integrations_news_briefing_get(state: State<'_, AppState>, day: String) -> AppResult<Option<StoredDigest<Briefing>>> {
    parse_day(&day)?;
    state.db.call(move |c| latest_digest(c, Kind::News, &day)).await
}

/// Verify the saved Cal.com key; returns the account email or username.
#[tauri::command]
#[specta::specta]
pub async fn integrations_calcom_check() -> AppResult<Option<String>> {
    match calcom::api_key().await? {
        Some(key) => calcom::me(&key).await.map(Some),
        None => Ok(None),
    }
}
