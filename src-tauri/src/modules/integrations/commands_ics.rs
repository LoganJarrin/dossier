//! Tauri commands for calendars subscribed by secret iCal address. The address
//! goes in once (subscribe) and never comes back out to the webview.

use tauri::{AppHandle, State};

use super::calendars::subscriptions::{self as store, IcsCalendar};
use super::ics::sync as ics_sync;
use super::sync::{emit_updated};
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

/// Subscription ids are uuid v4 in simple form.
pub fn check_id(id: &str) -> AppResult<()> {
    if id.len() == 32 && id.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(AppError::invalid("That calendar subscription id is not valid."))
    }
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_ics_list(state: State<'_, AppState>) -> AppResult<Vec<IcsCalendar>> {
    state.db.read(|c| store::list(c)).await
}

/// Subscribe by secret address (`https://…` or `webcal://…`). The feed is
/// fetched once first, so a wrong link is rejected before anything is saved.
#[tauri::command]
#[specta::specta]
pub async fn integrations_ics_subscribe(
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
    name: Option<String>,
) -> AppResult<IcsCalendar> {
    if name.as_ref().is_some_and(|n| n.chars().count() > 500) {
        return Err(AppError::invalid("That name is too long."));
    }
    let cal = crate::core::jobs::guarded("ics", crate::core::jobs::Mode::Wait, ics_sync::subscribe(&state.db, &url, name))
        .await?
        .ok_or_else(|| AppError::Internal("subscribe was skipped".into()))?;
    emit_updated(&app, "calendar");
    Ok(cal)
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_ics_rename(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> AppResult<()> {
    check_id(&id)?;
    let name = ics_sync::clean_name(Some(&name), None, "");
    if name.is_empty() {
        return Err(AppError::invalid("Give the calendar a name."));
    }
    let n = state.db.call(move |c| store::rename(c, &id, &name)).await?;
    if n == 0 {
        return Err(AppError::not_found("calendar subscription"));
    }
    emit_updated(&app, "calendar");
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_ics_remove(app: AppHandle, state: State<'_, AppState>, id: String) -> AppResult<()> {
    check_id(&id)?;
    ics_sync::unsubscribe(&state.db, &id).await?;
    emit_updated(&app, "calendar");
    Ok(())
}

/// Refresh one subscription now.
#[tauri::command]
#[specta::specta]
pub async fn integrations_ics_sync(app: AppHandle, state: State<'_, AppState>, id: String) -> AppResult<()> {
    check_id(&id)?;
    let res = crate::core::jobs::guarded("ics", crate::core::jobs::Mode::Wait, ics_sync::sync_one(&state.db, &id)).await;
    emit_updated(&app, "calendar");
    res.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_must_be_simple_uuids() {
        assert!(check_id(&uuid::Uuid::new_v4().simple().to_string()).is_ok());
        assert!(check_id("../../etc").is_err());
        assert!(check_id("").is_err());
    }
}
