//! Settings → Study → "Put study blocks on Google Calendar".

use tauri::State;

use super::gcal_store::{self, GcalStatus};
use super::{gcal_sync, settings};
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;
use crate::modules::integrations::accounts::store as integrations_repo;

#[tauri::command]
#[specta::specta]
pub async fn study_gcal_status(state: State<'_, AppState>) -> AppResult<GcalStatus> {
    state.db.call(|c| gcal_store::status(c)).await
}

/// Turn the feature on for a connected Google account, or off with `null`.
/// Turning it off stops syncing; the calendar stays in Google untouched.
#[tauri::command]
#[specta::specta]
pub async fn study_gcal_set(state: State<'_, AppState>, account: Option<String>) -> AppResult<GcalStatus> {
    let account = account.map(|a| a.trim().to_string());
    if let Some(a) = &account {
        if !crate::core::validate::is_email(a) {
            return Err(AppError::invalid("Choose one of your connected Google accounts."));
        }
    }
    let new_account = account.clone();
    let (status, previous) = state
        .db
        .call(move |c| {
            let previous = settings::google_blocks_account(c);
            let value = match &account {
                Some(a) => {
                    if integrations_repo::get_account(c, a)?.is_none() {
                        return Err(AppError::invalid("That Google account is not connected; connect it in Settings first."));
                    }
                    serde_json::json!({ "account": a })
                }
                None => serde_json::Value::Null,
            };
            crate::core::settings::put(c, settings::KEY_GOOGLE_BLOCKS, &value)?;
            Ok((gcal_store::status(c)?, previous))
        })
        .await?;
    // Moving to another account: take the upcoming blocks off the old one.
    if let (Some(old), Some(new)) = (previous, new_account) {
        if old != new {
            let db = state.db.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = gcal_sync::clear_account(&db, old).await {
                    log::warn!("study: removing blocks from the previous account failed: {e}");
                }
            });
        }
    }
    if status.account.is_some() {
        gcal_sync::request(&state.db);
    }
    Ok(status)
}

/// Sync now and report the result (errors are returned, not swallowed).
#[tauri::command]
#[specta::specta]
pub async fn study_gcal_sync(state: State<'_, AppState>) -> AppResult<GcalStatus> {
    gcal_sync::run(&state.db).await?;
    state.db.call(|c| gcal_store::status(c)).await
}
