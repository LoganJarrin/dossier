//! Native notifications. Every one goes through quiet hours (`core::quiet`),
//! so callers never check it themselves.

use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

use super::quiet::{self, NotifyKind};

const MAX_BODY_CHARS: usize = 180;

/// Show one notification now, or drop it during quiet hours.
pub fn notify(app: &AppHandle, kind: NotifyKind, title: &str, body: &str) {
    let (title, body) = (title.to_string(), body.chars().take(MAX_BODY_CHARS).collect::<String>());
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if !quiet::allows_app(&app, kind).await {
            log::debug!("notification held for quiet hours: {title}");
            return;
        }
        if let Err(e) = app.notification().builder().title(title).body(body).show() {
            log::warn!("notification failed: {e}");
        }
    });
}

/// Show queued notifications unless quiet hours hold them. Returns the
/// indexes that were shown, so the caller marks only those delivered and the
/// rest wait for the next try.
pub async fn show_queued(app: &AppHandle, kind: NotifyKind, items: &[(String, String)]) -> Vec<usize> {
    if items.is_empty() || !quiet::allows_app(app, kind).await {
        return Vec::new();
    }
    let mut shown = Vec::new();
    for (i, (title, body)) in items.iter().enumerate() {
        match app.notification().builder().title(title).body(body).show() {
            Ok(()) => shown.push(i),
            Err(e) => log::warn!("notification failed: {e}"),
        }
    }
    shown
}
