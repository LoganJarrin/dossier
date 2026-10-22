//! Settings → "Claude connector" commands.

use serde::Serialize;
use tauri::{AppHandle, State};

use super::config::{self, LastPush};
use super::{engine, push, snapshot};
use crate::core::db::Db;
use crate::core::error::AppResult;
use crate::core::AppState;

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorStatus {
    pub enabled: bool,
    /// The deployment's base URL, "" when not set.
    pub endpoint: String,
    pub has_secret: bool,
    pub last_push: Option<LastPush>,
    pub pushing: bool,
    pub max_bytes: usize,
}

async fn status(db: &Db) -> AppResult<ConnectorStatus> {
    let (enabled, endpoint, last_push) =
        db.call(|c| Ok((config::enabled(c), config::endpoint(c), config::last_push(c)))).await?;
    let has_secret = tokio::task::spawn_blocking(config::has_secret).await?.unwrap_or(false);
    Ok(ConnectorStatus {
        enabled,
        endpoint,
        has_secret,
        last_push,
        pushing: engine::is_running(),
        max_bytes: snapshot::MAX_BYTES,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn connector_status(state: State<'_, AppState>) -> AppResult<ConnectorStatus> {
    status(&state.db).await
}

/// Save the switch and address. Turning it on, or pointing it somewhere new,
/// forgets the last hash so the next push always sends.
#[tauri::command]
#[specta::specta]
pub async fn connector_set(state: State<'_, AppState>, enabled: bool, endpoint: String) -> AppResult<ConnectorStatus> {
    let endpoint = config::normalise_endpoint(&endpoint)?;
    let fresh = state
        .db
        .call(move |c| {
            let fresh = (enabled && !config::enabled(c)) || config::endpoint(c) != endpoint;
            crate::core::settings::put(c, config::KEY_ENABLED, &serde_json::json!(enabled))?;
            crate::core::settings::put(c, config::KEY_ENDPOINT, &serde_json::json!(endpoint))?;
            Ok(fresh)
        })
        .await?;
    if fresh {
        push::forget_hash(&state.db).await?;
    }
    if enabled {
        engine::request();
    }
    status(&state.db).await
}

/// Create a new 256-bit secret, keep it in the keychain and return it once so
/// the owner can set it as `DOSSIER_PUSH_SECRET` on Vercel.
#[tauri::command]
#[specta::specta]
pub async fn connector_generate_secret(state: State<'_, AppState>) -> AppResult<String> {
    let secret = config::generate_secret()?;
    let s2 = secret.clone();
    tokio::task::spawn_blocking(move || config::store_secret(&s2)).await??;
    push::forget_hash(&state.db).await?;
    engine::request();
    Ok(secret)
}

/// The saved secret, for "Copy secret". The connector secret is the one
/// keychain value the webview may read, because the owner must paste it
/// into the Vercel project.
#[tauri::command]
#[specta::specta]
pub async fn connector_secret_reveal() -> AppResult<Option<String>> {
    tokio::task::spawn_blocking(config::load_secret).await?
}

#[tauri::command]
#[specta::specta]
pub async fn connector_push_now(app: AppHandle, state: State<'_, AppState>) -> AppResult<ConnectorStatus> {
    engine::push_now(&app, &state.db).await?;
    status(&state.db).await
}
