//! System-level ambient signals, applied after every snapshot refresh: a
//! power assertion that keeps the Mac out of idle sleep while an agent works,
//! and the Dock badge with how many things need the owner. Both switch off in
//! Settings → Agents. Only calls out to macOS when the wanted state changes.

use std::sync::Mutex;

use rusqlite::Connection;
use tauri::{AppHandle, Manager};

use super::{settings, MAIN_LABEL};
use crate::core::error::AppResult;
use crate::modules::agents::queries as agents;

/// What the refresh reads alongside the snapshot.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Signals {
    pub keep_awake: bool,
    pub dock_badge: bool,
    /// Runs starting or working. A run parked on a permission prompt does not
    /// count, so an unanswered prompt does not keep the Mac up all night.
    pub working: i64,
    /// Threads asking for permission or help, plus failed runs not yet reviewed.
    pub needs_you: i64,
}

impl Signals {
    pub fn read(c: &Connection) -> AppResult<Self> {
        let (_, asking) = agents::needs_you(c, 0)?;
        Ok(Self {
            keep_awake: settings::keep_awake(c),
            dock_badge: settings::dock_badge(c),
            working: agents::run_counts(c)?.working,
            needs_you: asking + agents::failed_review_count(c)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAction {
    Hold,
    Release,
    Keep,
}

/// Hold the assertion while enabled and a run works; release it otherwise.
pub fn power_action(enabled: bool, working: i64, held: bool) -> PowerAction {
    match (enabled && working > 0, held) {
        (true, false) => PowerAction::Hold,
        (false, true) => PowerAction::Release,
        _ => PowerAction::Keep,
    }
}

/// The Dock badge to show: `None` clears it.
pub fn badge(enabled: bool, needs_you: i64) -> Option<i64> {
    (enabled && needs_you > 0).then_some(needs_you)
}

/// The assertion id while held.
static ASSERTION: Mutex<Option<u32>> = Mutex::new(None);
/// The badge last set; `None` until the first refresh sets one.
static BADGE: Mutex<Option<Option<i64>>> = Mutex::new(None);

pub fn apply(app: &AppHandle, s: &Signals) {
    apply_power(s);
    apply_badge(app, badge(s.dock_badge, s.needs_you));
}

fn apply_power(s: &Signals) {
    let Ok(mut held) = ASSERTION.lock() else { return };
    match power_action(s.keep_awake, s.working, held.is_some()) {
        PowerAction::Hold => match platform::hold() {
            Ok(id) => *held = Some(id),
            Err(e) => log::warn!("ambient: keep-awake assertion failed: {e}"),
        },
        PowerAction::Release => {
            if let Some(id) = held.take() {
                if let Err(e) = platform::release(id) {
                    log::warn!("ambient: keep-awake release failed: {e}");
                }
            }
        }
        PowerAction::Keep => {}
    }
}

fn apply_badge(app: &AppHandle, want: Option<i64>) {
    let Ok(mut last) = BADGE.lock() else { return };
    if *last == Some(want) {
        return;
    }
    let Some(w) = app.get_webview_window(MAIN_LABEL) else { return };
    match w.set_badge_count(want) {
        Ok(()) => *last = Some(want),
        Err(e) => log::warn!("ambient: dock badge failed: {e}"),
    }
}

/// On app exit: let the Mac sleep again.
pub fn shutdown() {
    let Ok(mut held) = ASSERTION.lock() else { return };
    if let Some(id) = held.take() {
        if let Err(e) = platform::release(id) {
            log::warn!("ambient: keep-awake release failed: {e}");
        }
    }
}

#[cfg(target_os = "macos")]
use super::power_macos as platform;

#[cfg(not(target_os = "macos"))]
mod platform {
    pub fn hold() -> Result<u32, String> {
        Ok(0)
    }
    pub fn release(_id: u32) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holds_only_while_enabled_and_a_run_works() {
        assert_eq!(power_action(true, 1, false), PowerAction::Hold);
        assert_eq!(power_action(true, 2, true), PowerAction::Keep);
        assert_eq!(power_action(true, 0, true), PowerAction::Release);
        assert_eq!(power_action(true, 0, false), PowerAction::Keep);
        assert_eq!(power_action(false, 3, true), PowerAction::Release);
        assert_eq!(power_action(false, 3, false), PowerAction::Keep);
    }

    #[test]
    fn the_badge_clears_at_zero_or_when_off() {
        assert_eq!(badge(true, 3), Some(3));
        assert_eq!(badge(true, 0), None);
        assert_eq!(badge(false, 3), None);
    }

    #[test]
    fn signals_count_asking_threads_and_unreviewed_failures() {
        use crate::modules::agents::testkit;
        crate::modules::test_db()
            .with(|c| {
                testkit::repo(c, "r", None)?;
                testkit::Thread { id: "perm", state: "needs_you", ..Default::default() }.insert(c)?;
                testkit::Thread { id: "f", ..Default::default() }.insert(c)?;
                c.execute("INSERT INTO agents_runs(thread_id, prompt, state, reviewed) VALUES ('f', 'p', 'failed', 0)", [])?;
                c.execute("INSERT INTO agents_runs(thread_id, prompt, state, reviewed) VALUES ('f', 'p', 'working', 0)", [])?;
                let s = Signals::read(c)?;
                assert_eq!(s, Signals { keep_awake: true, dock_badge: true, working: 1, needs_you: 2 });
                Ok(())
            })
            .unwrap();
    }
}
