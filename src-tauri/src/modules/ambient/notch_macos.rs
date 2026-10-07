//! The notch box as an NSPanel: borderless, transparent, above the menu bar,
//! on every Space and over full-screen apps, and non-activating (clicking it
//! never brings Dossier forward; the text field can still take keys).
//!
//! Hover is detected by polling the mouse location from Rust rather than by
//! DOM events, because WKWebView does not track the mouse in windows of an
//! inactive app. The poll sleeps while the box is turned off and is woken by
//! `set_hover_watch(true)` when it is shown again. Expanding resizes the panel
//! first and lets the webview animate into it; collapsing animates first and
//! shrinks the panel after.

use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, NSObjectProtocol};
use objc2::{sel, Message};
use objc2_app_kit::{NSEvent, NSResponder, NSScreen, NSView};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize};
use tauri::{AppHandle, Manager, WebviewUrl};
use tauri_specta::Event as _;
use tauri_nspanel::{CollectionBehavior, ManagerExt, PanelBuilder, PanelHandle, PanelLevel, StyleMask};

use super::notch::{self, NotchFrame, NotchState, ScreenMetrics};
use super::{settings, tauri_err, AmbientState, NOTCH_LABEL};
use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};

/// NSMainMenuWindowLevel (24) + 3: above the menu bar and its status items.
const NOTCH_LEVEL: i32 = 27;
const HOVER_POLL: Duration = Duration::from_millis(120);
/// How long the pointer may be away before the box folds up.
const LEAVE_GRACE: Duration = Duration::from_millis(350);
/// Matches the collapse animation in `src/modules/ambient/NotchView.tsx`.
const COLLAPSE_SHRINK_AFTER: Duration = Duration::from_millis(340);
/// Whether the box is meant to be on screen, as last set by `set_hover_watch`;
/// until then the hover loop reads the setting. Intent rather than
/// `is_visible`, so a box macOS hides with the app (⌘H) keeps its hover poll.
static HOVER_WANTED: AtomicU8 = AtomicU8::new(HOVER_UNSET);
const HOVER_UNSET: u8 = 0;
const HOVER_ON: u8 = 1;
const HOVER_OFF: u8 = 2;
/// Wakes the hover loop, which parks while the box is turned off.
/// `notify_one` keeps a permit, so a show just before the loop parks is kept.
static HOVER_WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();
/// Counts folds, so a shrink timer knows whether it is still the latest.
static FOLDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Whether the notch panel has been built.
pub fn available(app: &AppHandle) -> bool {
    panel(app).is_some()
}

/// Panel classes live in their own module: the macro brings objc2 names into
/// scope that would clash with the imports above.
mod panels {
    tauri_nspanel::tauri_panel! {
        panel!(DossierNotchPanel {
            config: {
                can_become_key_window: true,
                can_become_main_window: false,
                is_floating_panel: true
            }
        })
        panel!(DossierCapturePanel {
            config: {
                can_become_key_window: true,
                can_become_main_window: false,
                is_floating_panel: true
            }
        })
    }
}

pub use panels::DossierCapturePanel;
use panels::DossierNotchPanel;

fn main_thread() -> AppResult<MainThreadMarker> {
    MainThreadMarker::new().ok_or_else(|| AppError::Internal("the notch box must be built on the main thread".into()))
}

fn metrics_of(screen: &NSScreen) -> ScreenMetrics {
    let f = screen.frame();
    // safeAreaInsets and the auxiliary areas exist from macOS 12.
    let (safe_top, notch_width) = if screen.respondsToSelector(sel!(safeAreaInsets)) {
        let top = screen.safeAreaInsets().top;
        let (l, r) = (screen.auxiliaryTopLeftArea(), screen.auxiliaryTopRightArea());
        (top, notch::notch_width(f.size.width, top, l.size.width, r.size.width))
    } else {
        (0.0, None)
    };
    ScreenMetrics { x: f.origin.x, y: f.origin.y, width: f.size.width, height: f.size.height, safe_top, notch_width }
}

fn current_screen(mtm: MainThreadMarker) -> Option<ScreenMetrics> {
    let screens: Vec<ScreenMetrics> = NSScreen::screens(mtm).iter().map(|s| metrics_of(&s)).collect();
    notch::pick_screen(&screens)
}

fn ns_rect(f: NotchFrame) -> NSRect {
    NSRect::new(NSPoint::new(f.x, f.y), NSSize::new(f.width, f.height))
}

fn panel(app: &AppHandle) -> Option<PanelHandle<tauri::Wry>> {
    app.get_webview_panel(NOTCH_LABEL).ok()
}

/// Place the panel for the current screen and remember the layout. Main thread only.
fn apply_frame(app: &AppHandle, p: &PanelHandle<tauri::Wry>, expanded: bool) -> Option<NotchFrame> {
    let mtm = MainThreadMarker::new()?;
    let screen = current_screen(mtm)?;
    let frame = notch::frame(&screen, expanded);
    p.as_panel().setFrame_display(ns_rect(frame), true);
    if let Ok(mut g) = app.state::<AmbientState>().notch_layout.lock() {
        *g = notch::layout(&screen);
    }
    Some(frame)
}

/// Build and show the panel if the setting is on; otherwise it is built when
/// the setting is turned on (`ensure_created`). Called from `ambient::setup`
/// on the main thread.
pub fn create(app: &AppHandle, db: &Db) -> AppResult<()> {
    if !db.with(|c| Ok(settings::notch_enabled(c)))? {
        return Ok(());
    }
    build(app, true)
}

/// Build the panel once the setting is turned on, if it isn't there yet.
/// `set_visible` shows it.
pub async fn ensure_created(app: &AppHandle) -> AppResult<()> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let res = if available(&handle) { Ok(()) } else { build(&handle, false) };
        drop(tx.send(res));
    })
    .map_err(tauri_err)?;
    rx.await.map_err(|_| AppError::Internal("the notch box was not built".into()))?
}

/// Build the panel (shown when `enabled`) and start hover tracking. Main thread only.
fn build(app: &AppHandle, enabled: bool) -> AppResult<()> {
    let mtm = main_thread()?;
    let screen = current_screen(mtm).ok_or_else(|| AppError::Internal("no display found".into()))?;
    let start = notch::frame(&screen, false);
    let p = PanelBuilder::<_, DossierNotchPanel>::new(app, NOTCH_LABEL)
        .url(WebviewUrl::App("notch.html".into()))
        .title("Dossier notch")
        .size(tauri::Size::Logical(tauri::LogicalSize::new(start.width, start.height)))
        .level(PanelLevel::Custom(NOTCH_LEVEL))
        .add_style_mask(StyleMask::empty().nonactivating_panel())
        .collection_behavior(
            CollectionBehavior::new().can_join_all_spaces().stationary().full_screen_auxiliary().ignores_cycle(),
        )
        .hides_on_deactivate(false)
        .becomes_key_only_if_needed(true)
        .has_shadow(false)
        .transparent(true)
        .no_activate(true)
        .with_window(|w| {
            w.decorations(false)
                .transparent(true)
                .resizable(false)
                .shadow(false)
                .skip_taskbar(true)
                .visible(false)
                .focused(false)
                .accept_first_mouse(true)
        })
        .build()
        .map_err(tauri_err)?;
    apply_frame(app, &p, false);
    if enabled {
        p.order_front_regardless();
    }
    spawn_hover_watch(app.clone());
    Ok(())
}

/// Show or hide the box (Settings toggle, tray toggle).
pub fn set_visible(app: &AppHandle, visible: bool) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(p) = panel(&handle) else { return };
        let st = handle.state::<AmbientState>();
        st.notch_expanded.store(false, Ordering::SeqCst);
        // The webview always learns it is folded, so it never draws an open
        // box inside a folded frame when shown again.
        let layout = st.notch_layout.lock().map(|g| *g).unwrap_or_default();
        let _ = NotchState { expanded: false, layout }.emit_to(&handle, NOTCH_LABEL);
        if visible {
            apply_frame(&handle, &p, false);
            p.order_front_regardless();
        } else {
            p.hide();
        }
        set_hover_watch(visible);
    });
}

/// Turn hover polling on (the box was put on screen) or off (it was hidden
/// or disabled). Every path that shows or hides the notch panel calls this.
pub fn set_hover_watch(on: bool) {
    HOVER_WANTED.store(if on { HOVER_ON } else { HOVER_OFF }, Ordering::SeqCst);
    if on {
        HOVER_WAKE.notify_one();
    }
}

/// The hover loop parks only once the box is known to be off.
fn hover_parked(wanted: u8) -> bool {
    wanted == HOVER_OFF
}

/// Expand or fold the box. Expanding grows the panel immediately so the
/// webview can spring into the space; folding tells the webview first and
/// shrinks the panel once its animation is over.
pub fn set_expanded(app: &AppHandle, expanded: bool) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(p) = panel(&handle) else { return };
        if !p.is_visible() {
            return;
        }
        let st = handle.state::<AmbientState>();
        st.notch_expanded.store(expanded, Ordering::SeqCst);
        if expanded {
            apply_frame(&handle, &p, true);
        } else if p.as_panel().isKeyWindow() {
            p.resign_key_window();
        }
        let layout = st.notch_layout.lock().map(|g| *g).unwrap_or_default();
        let _ = NotchState { expanded, layout }.emit_to(&handle, NOTCH_LABEL);
        if !expanded {
            // Only the latest fold may shrink the panel; an older timer must
            // not cut a later fold's animation short.
            let fold = FOLDS.fetch_add(1, Ordering::SeqCst) + 1;
            let later = handle.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(COLLAPSE_SHRINK_AFTER).await;
                if FOLDS.load(Ordering::SeqCst) == fold {
                    shrink_if_collapsed(&later);
                }
            });
        }
    });
}

fn shrink_if_collapsed(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if handle.state::<AmbientState>().notch_expanded.load(Ordering::SeqCst) {
            return;
        }
        if let Some(p) = panel(&handle) {
            apply_frame(&handle, &p, false);
        }
    });
}

/// Keep the collapsed pill glued to the notch when displays change.
pub fn reposition(app: &AppHandle) {
    if app.state::<AmbientState>().notch_expanded.load(Ordering::SeqCst) {
        return;
    }
    shrink_if_collapsed(app);
}

/// Open the box for `for_how_long` without hover (a mail automation fired).
/// The hover loop folds it once that time has passed and the pointer is away.
pub fn flash(app: &AppHandle, for_how_long: Duration) {
    if let Ok(mut g) = app.state::<AmbientState>().notch_flash_until.lock() {
        *g = Some(Instant::now() + for_how_long);
    }
    set_expanded(app, true);
}

fn flashing(app: &AppHandle) -> bool {
    app.state::<AmbientState>()
        .notch_flash_until
        .lock()
        .map(|g| g.is_some_and(|until| Instant::now() < until))
        .unwrap_or(false)
}

/// What the hover loop needs to know, read on the main thread.
struct Probe {
    inside: bool,
    key: bool,
}

fn probe(app: &AppHandle) -> Option<Probe> {
    let p = panel(app)?;
    if !p.is_visible() {
        return None;
    }
    let f = p.as_panel().frame();
    let frame = NotchFrame { x: f.origin.x, y: f.origin.y, width: f.size.width, height: f.size.height };
    let m = NSEvent::mouseLocation();
    Some(Probe { inside: notch::contains(&frame, m.x, m.y), key: p.as_panel().isKeyWindow() })
}

fn spawn_hover_watch(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let db = app.state::<AmbientState>().db.clone();
        // A show or hide that came first wins over the stored setting.
        if let Ok(enabled) = db.call(|c| Ok(settings::notch_enabled(c))).await {
            let start = if enabled { HOVER_ON } else { HOVER_OFF };
            let _ = HOVER_WANTED.compare_exchange(HOVER_UNSET, start, Ordering::SeqCst, Ordering::SeqCst);
        }
        let mut away_since: Option<Instant> = None;
        loop {
            while hover_parked(HOVER_WANTED.load(Ordering::SeqCst)) {
                away_since = None;
                HOVER_WAKE.notified().await;
            }
            tokio::time::sleep(HOVER_POLL).await;
            let (tx, rx) = tokio::sync::oneshot::channel();
            let handle = app.clone();
            if app.run_on_main_thread(move || drop(tx.send(probe(&handle)))).is_err() {
                continue;
            }
            let Ok(Some(p)) = rx.await else {
                away_since = None;
                continue;
            };
            let expanded = app.state::<AmbientState>().notch_expanded.load(Ordering::SeqCst);
            if p.inside {
                away_since = None;
                if !expanded {
                    set_expanded(&app, true);
                }
            } else if expanded && !p.key && !flashing(&app) {
                let since = *away_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= LEAVE_GRACE {
                    away_since = None;
                    set_expanded(&app, false);
                }
            } else {
                away_since = None;
            }
        }
    });
}

/// The quick-capture panel: floats over everything (full-screen apps too),
/// takes keys without activating Dossier, follows you to the active Space.
pub fn build_capture_panel(app: &AppHandle, label: &str, url: &str, width: f64, height: f64) -> AppResult<()> {
    let url = url.to_string();
    PanelBuilder::<_, DossierCapturePanel>::new(app, label)
        .url(WebviewUrl::App(url.into()))
        .title("Quick capture")
        .size(tauri::Size::Logical(tauri::LogicalSize::new(width, height)))
        .level(PanelLevel::ModalPanel)
        .add_style_mask(StyleMask::empty().nonactivating_panel())
        .collection_behavior(CollectionBehavior::new().move_to_active_space().full_screen_auxiliary().ignores_cycle())
        .hides_on_deactivate(false)
        .has_shadow(true)
        .transparent(true)
        .no_activate(true)
        .with_window(|w| {
            w.decorations(false)
                .transparent(true)
                .resizable(false)
                .skip_taskbar(true)
                .visible(false)
                .focused(false)
                .accept_first_mouse(true)
        })
        .build()
        .map_err(tauri_err)?;
    Ok(())
}

fn find_view(view: &NSView, cls: &AnyClass, depth: u8) -> Option<Retained<NSView>> {
    if view.isKindOfClass(cls) {
        return Some(view.retain());
    }
    if depth == 0 {
        return None;
    }
    view.subviews().iter().find_map(|sub| find_view(&sub, cls, depth - 1))
}

/// Make the WKWebView first responder so typing reaches the input without a
/// click (and without `set_focus`, which would activate Dossier and bring the
/// main window forward).
fn focus_webview(p: &PanelHandle<tauri::Wry>) {
    let Some(cls) = AnyClass::get(c"WKWebView") else { return };
    let content = p.content_view();
    if let Some(web) = find_view(&content, cls, 3) {
        let responder: &NSResponder = &web;
        p.make_first_responder(Some(responder));
    }
}

/// Show the capture panel and give it the keyboard without activating Dossier.
pub fn show_capture(app: &AppHandle, label: &str) {
    if let Ok(p) = app.get_webview_panel(label) {
        p.show_and_make_key();
        focus_webview(&p);
    }
}

pub fn capture_visible(app: &AppHandle, label: &str) -> bool {
    app.get_webview_panel(label).map(|p| p.is_visible()).unwrap_or(false)
}

pub fn hide_capture(app: &AppHandle, label: &str) {
    if let Ok(p) = app.get_webview_panel(label) {
        p.hide();
    }
}

/// Give the keyboard back after a quick capture from the expanded box.
pub fn release(app: &AppHandle) {
    set_expanded(app, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hover_poll_parks_only_once_the_box_is_known_to_be_off() {
        assert!(hover_parked(HOVER_OFF));
        assert!(!hover_parked(HOVER_ON));
        assert!(!hover_parked(HOVER_UNSET));
    }
}
