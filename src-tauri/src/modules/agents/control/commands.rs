//! Settings → Agents → Local API.

use tauri::State;

use super::ControlStatus;
use crate::core::error::AppResult;
use crate::core::AppState;
use crate::modules::agents::AgentsState;

#[tauri::command]
#[specta::specta]
pub async fn agents_control_status(state: State<'_, AppState>, agents: State<'_, AgentsState>) -> AppResult<ControlStatus> {
    super::status(&agents.app, &state.db).await
}

/// Turning it on makes a token (keychain and `cli.json`) and opens the
/// listener; turning it off closes it and deletes both.
#[tauri::command]
#[specta::specta]
pub async fn agents_control_set_enabled(state: State<'_, AppState>, agents: State<'_, AgentsState>, enabled: bool) -> AppResult<ControlStatus> {
    super::set_enabled(&agents.app, &state.db, enabled).await?;
    super::status(&agents.app, &state.db).await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_control_rotate_token(state: State<'_, AppState>, agents: State<'_, AgentsState>) -> AppResult<ControlStatus> {
    super::rotate(&agents.app).await?;
    super::status(&agents.app, &state.db).await
}

/// The token, for the owner to copy into `claude mcp add`. The one place a
/// secret reaches the webview, and only on an explicit Reveal or Copy.
#[tauri::command]
#[specta::specta]
pub async fn agents_control_reveal_token() -> AppResult<String> {
    super::reveal_token()
}

/// Install the `dossier` shell CLI at `~/.local/bin/dossier`.
#[tauri::command]
#[specta::specta]
pub async fn agents_control_install_cli(state: State<'_, AppState>, agents: State<'_, AgentsState>) -> AppResult<ControlStatus> {
    tokio::task::spawn_blocking(super::install_cli).await??;
    super::status(&agents.app, &state.db).await
}
