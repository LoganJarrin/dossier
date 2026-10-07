//! The floating quick-capture window (`capture.html`). On macOS it is a
//! non-activating NSPanel so the app you were in stays in front; elsewhere it
//! is an undecorated, always-on-top window. It is created the first time it
//! is shown (global shortcut or tray), so its webview costs nothing until then.

use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager};
use tauri_specta::Event as _;

use super::{tauri_err, CAPTURE_LABEL};
use crate::core::error::{AppError, AppResult};

pub const WIDTH: f64 = 560.0;
pub const MIN_HEIGHT: f64 = 64.0;
pub const MAX_HEIGHT: f64 = 420.0;
/// The input sits this far down the screen, like Spotlight.
const TOP_FRACTION: f64 = 0.22;
const URL: &str = "capture.html";

/// Build the hidden window. Main thread only.
fn create(app: &AppHandle) -> AppResult<()> {
    #[cfg(target_os = "macos")]
    {
        super::notch_macos::build_capture_panel(app, CAPTURE_LABEL, URL, WIDTH, MIN_HEIGHT)
    }
    #[cfg(not(target_os = "macos"))]
    {
        tauri::WebviewWindowBuilder::new(app, CAPTURE_LABEL, tauri::WebviewUrl::App(URL.into()))
            .title("Quick capture")
            .inner_size(WIDTH, MIN_HEIGHT)
            .decorations(false)
            .transparent(true)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .visible(false)
            .build()
            .map(|_| ())
            .map_err(tauri_err)
    }
}

pub fn clamp_height(h: f64) -> f64 {
    if h.is_finite() {
        h.clamp(MIN_HEIGHT, MAX_HEIGHT)
    } else {
        MIN_HEIGHT
    }
}

/// Top-left (logical) for a window of `width` on a monitor at `origin` with `size`.
pub fn place(origin: (f64, f64), size: (f64, f64), width: f64) -> (f64, f64) {
    ((origin.0 + (size.0 - width) / 2.0).round(), (origin.1 + size.1 * TOP_FRACTION).round())
}

fn is_visible(app: &AppHandle) -> bool {
    #[cfg(target_os = "macos")]
    {
        super::notch_macos::capture_visible(app, CAPTURE_LABEL)
    }
    #[cfg(not(target_os = "macos"))]
    {
        app.get_webview_window(CAPTURE_LABEL).and_then(|w| w.is_visible().ok()).unwrap_or(false)
    }
}

/// Centre the window on the display under the pointer (or the primary one).
fn position(app: &AppHandle, w: &tauri::WebviewWindow) {
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten());
    let Some(m) = monitor else {
        let _ = w.center();
        return;
    };
    let scale = m.scale_factor();
    let origin = m.position().to_logical::<f64>(scale);
    let size = m.size().to_logical::<f64>(scale);
    let (x, y) = place((origin.x, origin.y), (size.width, size.height), WIDTH);
    let _ = w.set_size(LogicalSize::new(WIDTH, MIN_HEIGHT));
    let _ = w.set_position(LogicalPosition::new(x, y));
}

/// Sent to the capture webview each time its window is shown. No payload.
#[derive(Debug, Clone, serde::Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "ambient://capture-shown")]
pub struct CaptureShown;

/// Show the window, creating it on first use. A new webview misses
/// `CaptureShown`, but it starts empty and focuses its input when it mounts.
pub fn show(app: &AppHandle) {
    if app.get_webview_window(CAPTURE_LABEL).is_none() {
        if let Err(e) = create(app) {
            log::warn!("ambient: quick capture window failed: {e}");
            return;
        }
    }
    let Some(w) = app.get_webview_window(CAPTURE_LABEL) else {
        log::warn!("ambient: the quick capture window is missing");
        return;
    };
    position(app, &w);
    // The webview resets its input and refocuses on this event.
    let _ = CaptureShown.emit_to(app, CAPTURE_LABEL);
    #[cfg(target_os = "macos")]
    super::notch_macos::show_capture(app, CAPTURE_LABEL);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = w.show();
        let _ = w.set_focus();
    }
}

pub fn hide(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    super::notch_macos::hide_capture(app, CAPTURE_LABEL);
    #[cfg(not(target_os = "macos"))]
    if let Some(w) = app.get_webview_window(CAPTURE_LABEL) {
        let _ = w.hide();
    }
}

/// Shortcut and tray entry point. Window work runs on the main thread.
pub fn toggle(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if is_visible(&handle) {
            hide(&handle);
        } else {
            show(&handle);
        }
    });
}

/// Grow or shrink for suggestions, keeping the top edge where it is.
pub fn resize(app: &AppHandle, height: f64) -> AppResult<()> {
    let w = app.get_webview_window(CAPTURE_LABEL).ok_or_else(|| AppError::not_found("The quick capture window"))?;
    let scale = w.scale_factor().map_err(tauri_err)?;
    let top_left = w.outer_position().map_err(tauri_err)?.to_logical::<f64>(scale);
    w.set_size(LogicalSize::new(WIDTH, clamp_height(height))).map_err(tauri_err)?;
    w.set_position(top_left).map_err(tauri_err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heights_are_clamped() {
        assert_eq!(clamp_height(10.0), MIN_HEIGHT);
        assert_eq!(clamp_height(200.0), 200.0);
        assert_eq!(clamp_height(5000.0), MAX_HEIGHT);
        assert_eq!(clamp_height(f64::NAN), MIN_HEIGHT);
    }

    #[test]
    fn sits_centred_in_the_upper_part_of_the_display() {
        assert_eq!(place((0.0, 0.0), (1512.0, 982.0), WIDTH), (476.0, 216.0));
        assert_eq!(place((1512.0, -200.0), (1920.0, 1080.0), WIDTH), (2192.0, 38.0));
    }
}
