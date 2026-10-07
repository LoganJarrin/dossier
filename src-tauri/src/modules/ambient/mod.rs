//! ambient module: the menu bar item, the notch box (macOS only) and global
//! quick capture, plus the keep-awake power assertion and Dock badge
//! (`system`). It owns no tables; its settings live in the core `settings`
//! table (`ambient.notchEnabled`, `ambient.captureShortcut`,
//! `agents.keepAwake`, `agents.dockBadge`).
//! Commands are named `ambient_*`. See docs/ARCHITECTURE.md.
//!
//! Events: `ambient://snapshot` (to the notch), `ambient://notch` (expand /
//! fold; `agents://automation` also opens it for a few seconds), `ambient://capture-shown` (to capture), `ambient://navigate` and
//! `ambient://changed` (to the main window).

pub mod capture;
pub mod capture_submit;
pub mod capture_window;
pub mod commands;
pub mod icon;
pub mod notch;
#[cfg(target_os = "macos")]
pub mod notch_macos;
#[cfg(target_os = "macos")]
pub mod power_macos;
pub mod settings;
pub mod shortcut;
pub mod snapshot;
pub mod system;
pub mod tray;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::tray::TrayIcon;
use tauri::{AppHandle, Listener, Manager, RunEvent, Window, WindowEvent};
use tauri_specta::Event as _;

use crate::core::db::Db;
use crate::core::jobs;
use crate::core::error::{AppError, AppResult};
use notch::NotchLayout;
use snapshot::Snapshot;

pub const NOTCH_LABEL: &str = "notch";
pub const CAPTURE_LABEL: &str = "capture";
pub const MAIN_LABEL: &str = "main";

use crate::modules::agents::mail_auto::model::AutomationFired;

const REFRESH_EVERY: Duration = Duration::from_secs(60);
const REFRESH_DEBOUNCE: Duration = Duration::from_millis(150);
const SPINNER_TICK: Duration = Duration::from_millis(500);

/// How long the notch box stays open to show an automation.
const AUTOMATION_FLASH: Duration = Duration::from_secs(6);

/// Backend events that change what the tray and notch show. Listened to by
/// name: the payloads are not read here.
const REFRESH_TRIGGERS: &[&str] = &[
    crate::modules::agents::lifecycle::ThreadUpdated::NAME,
    crate::modules::agents::store::NeedsYou::NAME,
    crate::modules::agents::help::model::HelpEvent::NAME,
    AutomationFired::NAME,
    crate::modules::integrations::sync::IntegrationsUpdated::NAME,
    crate::core::quiet::QuietChanged::NAME,
];

/// Managed by Tauri next to `AppState`.
pub struct AmbientState {
    pub db: Db,
    pub tray: Mutex<Option<TrayIcon>>,
    pub snapshot: Mutex<Snapshot>,
    pub notch_expanded: AtomicBool,
    /// Layout of the display the notch box sits on (macOS; default elsewhere).
    pub notch_layout: Mutex<NotchLayout>,
    /// The box stays open until then without hover (an automation flash).
    pub notch_flash_until: Mutex<Option<Instant>>,
    /// Why the saved shortcut failed to register at startup.
    pub shortcut_error: Mutex<Option<String>>,
    spinner_frame: AtomicUsize,
}

impl AmbientState {
    fn new(db: Db) -> Self {
        Self {
            db,
            tray: Mutex::new(None),
            snapshot: Mutex::new(Snapshot::default()),
            notch_expanded: AtomicBool::new(false),
            notch_layout: Mutex::new(NotchLayout::default()),
            notch_flash_until: Mutex::new(None),
            shortcut_error: Mutex::new(None),
            spinner_frame: AtomicUsize::new(0),
        }
    }

    /// A copy of the last snapshot (empty until the first refresh).
    pub fn last_snapshot(&self) -> Snapshot {
        self.snapshot.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

/// Map a Tauri error onto the app's error type (ambient is the only module
/// that drives windows and menus directly).
pub fn tauri_err(e: tauri::Error) -> AppError {
    AppError::Internal(e.to_string())
}

/// Called once from `lib.rs` setup, on the main thread, after the database is
/// migrated. Builds the tray and (macOS, when the setting is on) the notch
/// panel, registers the saved shortcut and starts the refresh loops. The
/// capture window is built on first use, the notch when it is turned on.
pub fn setup(app: &AppHandle, db: Db) -> AppResult<()> {
    app.manage(AmbientState::new(db.clone()));
    tray::build(app)?;
    #[cfg(target_os = "macos")]
    if let Err(e) = notch_macos::create(app, &db) {
        log::warn!("ambient: notch box failed: {e}");
    }
    shortcut::register_saved(app, &db);
    for name in REFRESH_TRIGGERS {
        let handle = app.clone();
        app.listen_any(*name, move |_| schedule_refresh(&handle));
    }
    let handle = app.clone();
    app.listen_any(AutomationFired::NAME, move |_| flash_for_automation(&handle));
    spawn_loops(app.clone());
    Ok(())
}

/// Hook for `tauri::Builder::on_window_event`: closing the main window hides
/// it (Dossier keeps running in the menu bar; ⌘Q and the tray's Quit still
/// quit), and the capture window hides when it loses focus.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    match (window.label(), event) {
        (MAIN_LABEL, WindowEvent::CloseRequested { api, .. }) => {
            api.prevent_close();
            let _ = window.hide();
        }
        (CAPTURE_LABEL, WindowEvent::Focused(false)) => capture_window::hide(window.app_handle()),
        (NOTCH_LABEL | CAPTURE_LABEL, WindowEvent::CloseRequested { api, .. }) => api.prevent_close(),
        _ => {}
    }
}

/// Hook for `App::run`: a Dock click brings the hidden main window back, and
/// exit releases the keep-awake assertion.
pub fn on_run_event(app: &AppHandle, event: &RunEvent) {
    if let RunEvent::Exit = event {
        system::shutdown();
    }
    #[cfg(target_os = "macos")]
    if let RunEvent::Reopen { .. } = event {
        // The notch panel counts as a visible window, so the flag AppKit
        // passes is not useful here; look at the main window instead.
        let hidden = app
            .get_webview_window(MAIN_LABEL)
            .map(|w| !w.is_visible().unwrap_or(true))
            .unwrap_or(false);
        if hidden {
            show_main(app);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, event);
}

/// Show and focus the main window (tray "Open Dossier", Dock click, thread links).
pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN_LABEL) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Asks the main window's router to go to this path.
#[derive(Debug, Clone, serde::Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "ambient://navigate")]
pub struct AmbientNavigate(pub String);

/// Tells the main window that this module's data changed outside it.
#[derive(Debug, Clone, serde::Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "ambient://changed")]
pub struct AmbientChanged(pub String);

/// Show the main window and ask its router to go to `path` (e.g. `/agents/<id>`).
pub fn open_in_main(app: &AppHandle, path: &str) {
    show_main(app);
    if let Err(e) = AmbientNavigate(path.to_string()).emit_to(app, MAIN_LABEL) {
        log::warn!("ambient: navigate emit failed: {e}");
    }
}

/// Tell the main window that a module's data changed outside it (quick
/// capture wrote a note, a set or started a thread) so it refetches.
pub fn notify_changed(app: &AppHandle, module: &str) {
    let _ = AmbientChanged(module.to_string()).emit_to(app, MAIN_LABEL);
}

/// Open the notch box for a few seconds so the automation line (rendered by
/// `NotchView` from the same event) is seen. Quiet hours hold it, like the
/// notification; the work itself is queued either way.
fn flash_for_automation(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if !crate::core::quiet::allows_app(&app, crate::core::quiet::NotifyKind::AgentUpdate).await {
            return;
        }
        #[cfg(target_os = "macos")]
        notch_macos::flash(&app, AUTOMATION_FLASH);
        #[cfg(not(target_os = "macos"))]
        let _ = (&app, AUTOMATION_FLASH);
    });
}

static REFRESHES: jobs::Debounced = jobs::Debounced::new(REFRESH_DEBOUNCE);

/// Wakes the spinner loop, which sleeps while the snapshot shows nothing to
/// spin for. `notify_one` keeps a permit, so a wake just before it parks is kept.
static SPINNER_WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// Coalesce bursts of backend events into one refresh.
pub fn schedule_refresh(app: &AppHandle) {
    let app = app.clone();
    REFRESHES.request(move || async move { refresh(&app).await });
}

/// Rebuild the snapshot, then push it to the tray and the notch window and
/// apply the keep-awake assertion and Dock badge.
/// Refreshes run one at a time, so an older snapshot never lands last.
pub async fn refresh(app: &AppHandle) {
    let res = jobs::guarded("ambient.refresh", jobs::Mode::Wait, async {
        let st = app.state::<AmbientState>();
        let (snap, signals) = st.db.read(|c| Ok((snapshot::build(c)?, system::Signals::read(c)?))).await?;
        if let Ok(mut g) = st.snapshot.lock() {
            *g = snap.clone();
        }
        if snap.spins() {
            SPINNER_WAKE.notify_one();
        }
        tray::apply(app, &snap);
        system::apply(app, &signals);
        let _ = snap.emit_to(app, NOTCH_LABEL);
        // Screens come and go; keep the pill glued to the notch.
        #[cfg(target_os = "macos")]
        notch_macos::reposition(app);
        Ok(())
    })
    .await;
    if let Err(e) = res {
        log::warn!("ambient: refresh failed: {e}");
    }
}

fn spawn_loops(app: AppHandle) {
    let periodic = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(1)).await;
        loop {
            refresh(&periodic).await;
            tokio::time::sleep(REFRESH_EVERY).await;
        }
    });
    tauri::async_runtime::spawn(async move {
        loop {
            if !app.state::<AmbientState>().last_snapshot().spins() {
                SPINNER_WAKE.notified().await;
                continue;
            }
            tokio::time::sleep(SPINNER_TICK).await;
            let st = app.state::<AmbientState>();
            let snap = st.last_snapshot();
            if snap.spins() {
                let frame = st.spinner_frame.fetch_add(1, Ordering::Relaxed) + 1;
                tray::set_title(app.state::<AmbientState>().inner(), &snap, frame);
            }
        }
    });
}
