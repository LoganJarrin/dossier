//! Tauri commands for App Store Connect. The Issuer ID and Key ID are saved
//! through the core `secret_set` command; the private key only through
//! `integrations_asc_import_key` (a .p8 path the owner picked) or
//! `integrations_asc_save_key` (pasted text). Nothing here returns the key.

use std::path::PathBuf;

use serde::Serialize;
use tauri::{AppHandle, State};

use super::creds::{self, Configured, MAX_PEM_BYTES};
use super::model::{AppInfo, AppSnapshot};
use super::{api, engine, store};
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AscStatus {
    pub configured: Configured,
    /// All three secrets are saved, so checks run.
    pub ready: bool,
    pub apps: Vec<AppSnapshot>,
    pub checked_at: Option<String>,
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_asc_status(state: State<'_, AppState>) -> AppResult<AscStatus> {
    let configured = creds::configured().await?;
    let (apps, checked_at) = state.db.call(|c| Ok((store::list(c)?, store::last_checked(c)?))).await?;
    Ok(AscStatus { ready: configured.complete(), configured, apps, checked_at })
}

/// Read a .p8 file the owner chose and keep it in the keychain only.
#[tauri::command]
#[specta::specta]
pub async fn integrations_asc_import_key(path: String) -> AppResult<()> {
    let path = PathBuf::from(path.trim());
    let is_p8 = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("p8"));
    if !path.is_absolute() || !is_p8 {
        return Err(AppError::invalid("Choose the .p8 file you downloaded from App Store Connect."));
    }
    let meta = tokio::fs::metadata(&path).await?;
    if !meta.is_file() || meta.len() > MAX_PEM_BYTES as u64 {
        return Err(AppError::invalid("That file is not an App Store Connect .p8 key."));
    }
    let raw = tokio::fs::read_to_string(&path)
        .await
        .map_err(|_| AppError::invalid("That file could not be read as text. Choose the .p8 key Apple downloaded."))?;
    creds::save_private_key(raw).await
}

/// Keep a pasted private key (the contents of the .p8) in the keychain only.
#[tauri::command]
#[specta::specta]
pub async fn integrations_asc_save_key(pem: String) -> AppResult<()> {
    creds::save_private_key(pem).await
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_asc_remove_key() -> AppResult<()> {
    creds::delete_private_key().await
}

/// List the apps the saved key can see, without storing anything.
#[tauri::command]
#[specta::specta]
pub async fn integrations_asc_test() -> AppResult<Vec<AppInfo>> {
    let Some(c) = creds::load().await? else {
        return Err(AppError::invalid("Save the Issuer ID, Key ID and private key first."));
    };
    api::apps(&c).await
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_asc_check_now(app: AppHandle, state: State<'_, AppState>) -> AppResult<AscStatus> {
    engine::check_now(&app, &state.db).await?;
    integrations_asc_status(state).await
}
