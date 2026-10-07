//! The menu bar item: a template glyph, a compact status title and a menu
//! that lists what needs you, what is running and the next event.

use chrono::{DateTime, Utc};
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_opener::OpenerExt;

use super::snapshot::Snapshot;
use super::{capture_window, icon, open_in_main, shortcut, tauri_err, AmbientState};
use crate::core::error::AppResult;

pub const TRAY_ID: &str = "dossier";
const ID_OPEN: &str = "ambient.open";
const ID_CAPTURE: &str = "ambient.capture";
const ID_EVENT: &str = "ambient.event";
const ID_NOTCH: &str = "ambient.notch";
const ID_QUIT: &str = "ambient.quit";
const THREAD_PREFIX: &str = "ambient.thread:";
const MAX_ITEM_CHARS: usize = 48;

/// Frames for the "running" title; one step every half second.
pub const SPINNER: [&str; 4] = ["◐", "◓", "◑", "◒"];

/// The compact title next to the glyph, or `None` when nothing matters.
/// macOS tray titles are plain text, so "needs you" is marked with a dot
/// rather than a colour.
pub fn title_for(needs_you: usize, running: usize, frame: usize) -> Option<String> {
    if needs_you > 0 {
        Some(format!("● {needs_you}"))
    } else if running > 0 {
        Some(format!("{} {running} running", SPINNER[frame % SPINNER.len()]))
    } else {
        None
    }
}

/// "in 25 min", "in 1 h 05 min", or "now" once the event has started.
pub fn relative_label(start_at: &str, now: DateTime<Utc>) -> String {
    let Ok(start) = DateTime::parse_from_rfc3339(start_at) else {
        return String::new();
    };
    let mins = (start.with_timezone(&Utc) - now).num_minutes();
    if mins < 1 {
        "now".into()
    } else if mins < 60 {
        format!("in {mins} min")
    } else {
        format!("in {} h {:02} min", mins / 60, mins % 60)
    }
}

fn truncate(s: &str, max: usize) -> String {
    let t = s.trim();
    if t.chars().count() <= max {
        t.to_string()
    } else {
        let cut: String = t.chars().take(max - 1).collect();
        format!("{}…", cut.trim_end())
    }
}

pub fn build(app: &AppHandle) -> AppResult<()> {
    let image = Image::new_owned(icon::render(), icon::SIZE, icon::SIZE);
    let menu = menu(app, &Snapshot::default()).map_err(tauri_err)?;
    let tray = TrayIconBuilder::with_id(TRAY_ID)
        .icon(image)
        .icon_as_template(true)
        .tooltip("Dossier")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(on_menu_event)
        .build(app)
        .map_err(tauri_err)?;
    let st = app.state::<AmbientState>();
    if let Ok(mut g) = st.tray.lock() {
        *g = Some(tray);
    }
    Ok(())
}

/// Replace the menu and title after a refresh.
pub fn apply(app: &AppHandle, snap: &Snapshot) {
    let st = app.state::<AmbientState>();
    match menu(app, snap) {
        Ok(m) => {
            if let Ok(g) = st.tray.lock() {
                if let Some(t) = g.as_ref() {
                    if let Err(e) = t.set_menu(Some(m)) {
                        log::warn!("ambient: tray menu update failed: {e}");
                    }
                }
            }
        }
        Err(e) => log::warn!("ambient: tray menu build failed: {e}"),
    }
    set_title(st.inner(), snap, 0);
}

pub fn set_title(st: &AmbientState, snap: &Snapshot, frame: usize) {
    if let Ok(g) = st.tray.lock() {
        if let Some(t) = g.as_ref() {
            // Quiet hours: only agents that need you earn a title.
            let running = if snap.quiet { 0 } else { snap.running.len() };
            let _ = t.set_title(title_for(snap.needs_you.len(), running, frame));
        }
    }
}

fn item(app: &AppHandle, id: &str, text: &str, enabled: bool) -> tauri::Result<MenuItem<Wry>> {
    MenuItem::with_id(app, id, text, enabled, None::<&str>)
}

fn menu(app: &AppHandle, snap: &Snapshot) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::with_id(app, "ambient-tray")?;
    let mut items: Vec<Box<dyn IsMenuItem<Wry>>> = Vec::new();

    items.push(Box::new(item(app, ID_OPEN, "Open Dossier", true)?));
    // The accelerator column shows the shortcut natively on macOS; Tauri
    // drops accelerators it cannot parse, so elsewhere it goes in the label.
    let capture = if cfg!(target_os = "macos") {
        MenuItem::with_id(app, ID_CAPTURE, "Quick capture", true, Some(snap.shortcut.as_str()))?
    } else {
        item(app, ID_CAPTURE, &format!("Quick capture ({})", shortcut::pretty(&snap.shortcut)), true)?
    };
    items.push(Box::new(capture));
    items.push(Box::new(PredefinedMenuItem::separator(app)?));

    if snap.needs_you.is_empty() && snap.running.is_empty() {
        items.push(Box::new(item(app, "ambient.none", "No agents running", false)?));
    }
    if !snap.needs_you.is_empty() {
        items.push(Box::new(item(app, "ambient.h-needs", &format!("Needs you ({})", snap.needs_you.len()), false)?));
        for t in &snap.needs_you {
            let text = format!("● {} — {}", truncate(&t.title, MAX_ITEM_CHARS), t.repo_name);
            items.push(Box::new(item(app, &format!("{THREAD_PREFIX}{}", t.thread_id), &text, true)?));
        }
    }
    if !snap.running.is_empty() {
        items.push(Box::new(item(app, "ambient.h-running", &format!("Running ({})", snap.running.len()), false)?));
        for t in &snap.running {
            let state = if t.state == crate::modules::agents::state::ThreadState::Queued { " · queued" } else { "" };
            let text = format!("{} — {}{state}", truncate(&t.title, MAX_ITEM_CHARS), t.repo_name);
            items.push(Box::new(item(app, &format!("{THREAD_PREFIX}{}", t.thread_id), &text, true)?));
        }
    }
    items.push(Box::new(PredefinedMenuItem::separator(app)?));

    if let Some(ev) = &snap.next_event {
        let text = format!("{} · {}", truncate(&ev.title, MAX_ITEM_CHARS), relative_label(&ev.start_at, Utc::now()));
        items.push(Box::new(item(app, ID_EVENT, &text, ev.link.is_some())?));
        items.push(Box::new(PredefinedMenuItem::separator(app)?));
    }

    if snap.is_mac {
        items.push(Box::new(CheckMenuItem::with_id(app, ID_NOTCH, "Show notch box", true, snap.notch_enabled, None::<&str>)?));
        items.push(Box::new(PredefinedMenuItem::separator(app)?));
    }
    items.push(Box::new(MenuItem::with_id(app, ID_QUIT, "Quit Dossier", true, Some("CmdOrCtrl+Q"))?));

    for i in &items {
        menu.append(i.as_ref())?;
    }
    Ok(menu)
}

fn on_menu_event(app: &AppHandle, event: MenuEvent) {
    let id = event.id().as_ref();
    match id {
        ID_OPEN => super::show_main(app),
        ID_CAPTURE => capture_window::toggle(app),
        ID_QUIT => app.exit(0),
        ID_NOTCH => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                // Read the saved setting, not the snapshot, which can be a minute old.
                let enabled = match app.state::<AmbientState>().db.call(|c| Ok(super::settings::notch_enabled(c))).await {
                    Ok(v) => v,
                    Err(e) => return log::warn!("ambient: reading the notch setting failed: {e}"),
                };
                if let Err(e) = super::commands::set_notch_enabled(&app, !enabled).await {
                    log::warn!("ambient: toggling the notch box failed: {e}");
                }
            });
        }
        ID_EVENT => {
            let link = app.state::<AmbientState>().last_snapshot().next_event.and_then(|e| e.link);
            if let Some(url) = link {
                if let Err(e) = app.opener().open_url(url, None::<&str>) {
                    log::warn!("ambient: opening the event failed: {e}");
                }
            }
        }
        other => {
            if let Some(thread_id) = other.strip_prefix(THREAD_PREFIX) {
                open_in_main(app, &format!("/agents/{thread_id}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_marks_needs_you_first() {
        assert_eq!(title_for(1, 3, 0).as_deref(), Some("● 1"));
        assert_eq!(title_for(2, 0, 7).as_deref(), Some("● 2"));
    }

    #[test]
    fn title_spins_while_agents_run() {
        assert_eq!(title_for(0, 2, 0).as_deref(), Some("◐ 2 running"));
        assert_eq!(title_for(0, 2, 1).as_deref(), Some("◓ 2 running"));
        assert_eq!(title_for(0, 1, 4).as_deref(), Some("◐ 1 running"));
    }

    #[test]
    fn title_is_empty_when_idle() {
        assert_eq!(title_for(0, 0, 0), None);
    }

    #[test]
    fn relative_labels() {
        let now = DateTime::parse_from_rfc3339("2026-10-07T14:00:00Z").unwrap().with_timezone(&Utc);
        assert_eq!(relative_label("2026-10-07T14:25:00Z", now), "in 25 min");
        assert_eq!(relative_label("2026-10-07T15:05:00Z", now), "in 1 h 05 min");
        assert_eq!(relative_label("2026-10-07T13:50:00Z", now), "now");
        assert_eq!(relative_label("not a date", now), "");
    }

    #[test]
    fn truncates_long_titles_with_an_ellipsis() {
        assert_eq!(truncate("short", 10), "short");
        let long = "a".repeat(60);
        let t = truncate(&long, 48);
        assert_eq!(t.chars().count(), 48);
        assert!(t.ends_with('…'));
    }
}
