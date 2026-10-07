//! The `ambient_*` IPC surface used by the notch and capture windows and by
//! the "Menu bar & notch" block in Settings.

use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

use super::capture_submit::{self, RepoChoice, SubmitInput, SubmitResult};
use super::notch::NotchLayout;
use super::snapshot::{self, Snapshot};
use super::{capture_window, open_in_main, refresh, settings, shortcut, AmbientState};
use crate::core::error::{AppError, AppResult};

const MAX_THREAD_ID: usize = 64;

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AmbientSettings {
    pub notch_enabled: bool,
    pub shortcut: String,
    pub shortcut_pretty: String,
    /// Why the saved shortcut could not be registered at startup, if it could not.
    pub shortcut_error: Option<String>,
    /// The notch box only exists on macOS.
    pub notch_supported: bool,
}

async fn current_settings(st: &AmbientState) -> AppResult<AmbientSettings> {
    let (notch_enabled, shortcut) =
        st.db.call(|c| Ok((settings::notch_enabled(c), settings::capture_shortcut(c)))).await?;
    Ok(AmbientSettings {
        notch_enabled,
        shortcut_pretty: shortcut::pretty(&shortcut),
        shortcut,
        shortcut_error: st.shortcut_error.lock().ok().and_then(|g| g.clone()),
        notch_supported: cfg!(target_os = "macos"),
    })
}

/// Persist the notch setting and show or hide the box. Shared with the tray toggle.
pub async fn set_notch_enabled(app: &AppHandle, enabled: bool) -> AppResult<()> {
    #[cfg(target_os = "macos")]
    if enabled {
        if let Err(e) = super::notch_macos::ensure_created(app).await {
            log::warn!("ambient: notch box failed: {e}");
            return Err(AppError::Conflict("The notch box couldn’t start this time. Try again, or restart Dossier.".into()));
        }
    }
    let st = app.state::<AmbientState>();
    st.db.call(move |c| crate::core::settings::put(c, settings::NOTCH_ENABLED, &serde_json::Value::Bool(enabled))).await?;
    #[cfg(target_os = "macos")]
    super::notch_macos::set_visible(app, enabled);
    refresh(app).await;
    Ok(())
}

/// Thread ids are UUIDs; accept nothing that could escape the route.
pub fn valid_thread_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_THREAD_ID && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

#[tauri::command]
#[specta::specta]
pub async fn ambient_snapshot(app: AppHandle, st: State<'_, AmbientState>) -> AppResult<Snapshot> {
    let last = st.last_snapshot();
    if !last.generated_at.is_empty() {
        return Ok(last);
    }
    let snap = st.db.read(|c| snapshot::build(c)).await?;
    refresh(&app).await;
    Ok(snap)
}

#[tauri::command]
#[specta::specta]
pub fn ambient_notch_layout(st: State<'_, AmbientState>) -> NotchLayout {
    st.notch_layout.lock().map(|g| *g).unwrap_or_default()
}

#[tauri::command]
#[specta::specta]
pub async fn ambient_settings(st: State<'_, AmbientState>) -> AppResult<AmbientSettings> {
    current_settings(&st).await
}

#[tauri::command]
#[specta::specta]
pub async fn ambient_set_notch_enabled(app: AppHandle, enabled: bool) -> AppResult<AmbientSettings> {
    set_notch_enabled(&app, enabled).await?;
    current_settings(&app.state::<AmbientState>()).await
}

/// Register the new shortcut; on failure the old one stays saved and the
/// error says why (usually another app owns the combination).
#[tauri::command]
#[specta::specta]
pub async fn ambient_set_shortcut(app: AppHandle, shortcut: String) -> AppResult<AmbientSettings> {
    let st = app.state::<AmbientState>();
    shortcut::set(&app, &st.db, shortcut).await?;
    if let Ok(mut g) = st.shortcut_error.lock() {
        *g = None;
    }
    refresh(&app).await;
    current_settings(&st).await
}

/// Focus the main window on an agent thread (notch rows).
#[tauri::command]
#[specta::specta]
pub fn ambient_open_thread(app: AppHandle, thread_id: String) -> AppResult<()> {
    if !valid_thread_id(&thread_id) {
        return Err(AppError::invalid("That is not a thread id."));
    }
    #[cfg(target_os = "macos")]
    super::notch_macos::release(&app);
    open_in_main(&app, &format!("/agents/{thread_id}"));
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn ambient_open_main(app: AppHandle) {
    #[cfg(target_os = "macos")]
    super::notch_macos::release(&app);
    super::show_main(&app);
}

/// Re-apply the ambient surfaces now, after Settings changes the keep-awake
/// or Dock badge switch through `settings_set`.
#[tauri::command]
#[specta::specta]
pub async fn ambient_refresh(app: AppHandle) {
    refresh(&app).await;
}

/// Open the next event's meeting link (or its calendar page). The URL comes
/// from the snapshot, never from the webview.
#[tauri::command]
#[specta::specta]
pub fn ambient_open_event(app: AppHandle, st: State<'_, AmbientState>) -> AppResult<()> {
    let link = st.last_snapshot().next_event.and_then(|e| e.link).ok_or_else(|| AppError::not_found("A meeting link"))?;
    app.opener().open_url(link, None::<&str>).map_err(|e| AppError::External(format!("Could not open the link: {e}")))
}

/// The notch's text field is done with the keyboard: fold the box.
#[tauri::command]
#[specta::specta]
pub fn ambient_notch_release(app: AppHandle) {
    #[cfg(target_os = "macos")]
    super::notch_macos::release(&app);
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

#[tauri::command]
#[specta::specta]
pub fn ambient_capture_hide(app: AppHandle) {
    capture_window::hide(&app);
}

#[tauri::command]
#[specta::specta]
pub fn ambient_capture_resize(app: AppHandle, height: f64) -> AppResult<()> {
    capture_window::resize(&app, height)
}

#[tauri::command]
#[specta::specta]
pub async fn ambient_capture_repos(st: State<'_, AmbientState>) -> AppResult<Vec<RepoChoice>> {
    st.db.call(|c| capture_submit::repo_choices(c)).await
}

#[tauri::command]
#[specta::specta]
pub async fn ambient_capture_submit(app: AppHandle, input: SubmitInput) -> AppResult<SubmitResult> {
    capture_submit::submit(&app, input).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thread_ids_are_checked() {
        assert!(valid_thread_id("6f1c2a9e-4b1d-4c55-9a39-0d5f1c1e2b3a"));
        assert!(!valid_thread_id(""));
        assert!(!valid_thread_id("../settings"));
        assert!(!valid_thread_id("a/b"));
        assert!(!valid_thread_id(&"a".repeat(65)));
    }
}
