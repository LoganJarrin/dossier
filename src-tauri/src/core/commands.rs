use serde_json::Value;
use tauri::State;

use super::error::{AppError, AppResult};
use super::{secrets, AppState};

fn check_key(key: &str) -> AppResult<()> {
    let ok = !key.is_empty()
        && key.len() <= 120
        && key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if ok {
        Ok(())
    } else {
        Err(AppError::invalid("setting keys are 1–120 chars of [a-z0-9._-]"))
    }
}

#[tauri::command]
#[specta::specta]
pub async fn settings_get(state: State<'_, AppState>, key: String) -> AppResult<Option<Value>> {
    check_key(&key)?;
    let stored = state.db.call({
        let key = key.clone();
        move |c| super::settings::raw(c, &key)
    })
    .await?;
    Ok(stored.or_else(|| super::personal::setting_default(&key)))
}

#[tauri::command]
#[specta::specta]
pub async fn settings_set(state: State<'_, AppState>, key: String, value: Value) -> AppResult<()> {
    check_key(&key)?;
    state.db.call(move |c| super::settings::put(c, &key, &value)).await
}

#[tauri::command]
#[specta::specta]
pub async fn secret_set(name: String, value: String) -> AppResult<()> {
    tokio::task::spawn_blocking(move || secrets::set(&name, value.trim())).await?
}

/// Presence only; on macOS this never reads the protected value, so it does
/// not trigger a keychain access prompt.
#[tauri::command]
#[specta::specta]
pub async fn secret_exists(name: String) -> AppResult<bool> {
    tokio::task::spawn_blocking(move || secrets::exists(&name)).await?
}

#[tauri::command]
#[specta::specta]
pub async fn secret_delete(name: String) -> AppResult<()> {
    tokio::task::spawn_blocking(move || secrets::delete(&name)).await?
}

/// Set, read back and delete a throwaway keychain entry. Never fails as a
/// command: the outcome is in the payload so Settings can show it inline.
#[tauri::command]
#[specta::specta]
pub async fn secrets_health() -> AppResult<secrets::SecretsHealth> {
    Ok(tokio::task::spawn_blocking(secrets::health).await?)
}
