//! Quiet hours: a weekly window (school, by default Mon–Fri 08:00–15:00) in
//! which Dossier sends no notifications and the notch / menu bar stay calm.
//! Agents that need you (permission prompts, `needs_you`) still come through
//! unless `allowAgentsNeedingYou` is off.
//!
//! The setting lives in the core `settings` table under `core.quietHours`.

use chrono::{Datelike, Duration, Local, NaiveDateTime, NaiveTime, Timelike, Weekday};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event as _;

use super::error::{AppError, AppResult};
use super::AppState;

pub const KEY: &str = "core.quietHours";
pub const DAY_NAMES: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct QuietHours {
    pub enabled: bool,
    /// Days the window starts on, as `mon`…`sun`.
    pub days: Vec<String>,
    /// Local `HH:MM`. When `end` is earlier than `start` the window runs overnight.
    pub start: String,
    pub end: String,
    pub allow_agents_needing_you: bool,
}

impl Default for QuietHours {
    fn default() -> Self {
        Self {
            enabled: true,
            days: DAY_NAMES[..5].iter().map(|d| d.to_string()).collect(),
            start: "08:00".into(),
            end: "15:00".into(),
            allow_agents_needing_you: true,
        }
    }
}

/// What a notification is about; only agents that need you may break quiet hours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyKind {
    AgentNeedsYou,
    AgentUpdate,
    Reminder,
    Other,
}

fn day_name(d: Weekday) -> &'static str {
    DAY_NAMES[d.num_days_from_monday() as usize]
}

fn parse_hm(s: &str) -> Option<u32> {
    let t = NaiveTime::parse_from_str(s.trim(), "%H:%M").ok()?;
    Some(t.hour() * 60 + t.minute())
}

fn starts_on(cfg: &QuietHours, d: Weekday) -> bool {
    cfg.days.iter().any(|x| x == day_name(d))
}

/// Whether `now` (local wall-clock time) falls inside the quiet window. The
/// window is `[start, end)`; an overnight window belongs to the day it starts.
pub fn is_quiet(now: NaiveDateTime, cfg: &QuietHours) -> bool {
    if !cfg.enabled {
        return false;
    }
    let (Some(start), Some(end)) = (parse_hm(&cfg.start), parse_hm(&cfg.end)) else {
        return false;
    };
    if start == end {
        return false;
    }
    let t = now.hour() * 60 + now.minute();
    let today = now.weekday();
    if start < end {
        return starts_on(cfg, today) && t >= start && t < end;
    }
    let yesterday = (now - Duration::days(1)).weekday();
    (starts_on(cfg, today) && t >= start) || (starts_on(cfg, yesterday) && t < end)
}

pub fn should_notify(kind: NotifyKind, now: NaiveDateTime, cfg: &QuietHours) -> bool {
    if !is_quiet(now, cfg) {
        return true;
    }
    kind == NotifyKind::AgentNeedsYou && cfg.allow_agents_needing_you
}

/// Check a config from the webview: known days, valid times.
pub fn validate(cfg: &QuietHours) -> AppResult<QuietHours> {
    if parse_hm(&cfg.start).is_none() || parse_hm(&cfg.end).is_none() {
        return Err(AppError::invalid("Quiet hours need start and end times written as HH:MM."));
    }
    if cfg.days.iter().any(|d| !DAY_NAMES.contains(&d.as_str())) {
        return Err(AppError::invalid("Quiet hours days must be mon, tue, wed, thu, fri, sat or sun."));
    }
    let days = DAY_NAMES.iter().filter(|d| cfg.days.iter().any(|x| x == *d)).map(|d| d.to_string()).collect();
    Ok(QuietHours { days, start: cfg.start.trim().into(), end: cfg.end.trim().into(), ..cfg.clone() })
}

/// The saved config, or the default when it is missing or unreadable.
pub fn load(c: &Connection) -> QuietHours {
    super::settings::get(c, KEY).unwrap_or_default()
}

fn save(c: &Connection, cfg: &QuietHours) -> AppResult<()> {
    super::settings::put(c, KEY, cfg)
}

fn now_local() -> NaiveDateTime {
    Local::now().naive_local()
}

pub fn quiet_now(c: &Connection) -> bool {
    is_quiet(now_local(), &load(c))
}

/// Whether a notification of `kind` may be shown now, reading the saved config.
pub fn allows(c: &Connection, kind: NotifyKind) -> bool {
    should_notify(kind, now_local(), &load(c))
}

/// Async form for notification sites that hold an `AppHandle`. Fails open:
/// if the setting cannot be read, the notification is shown.
pub async fn allows_app(app: &AppHandle, kind: NotifyKind) -> bool {
    let Some(db) = app.try_state::<AppState>().map(|s| s.db.clone()) else {
        return true;
    };
    match db.call(move |c| Ok(allows(c, kind))).await {
        Ok(ok) => ok,
        Err(e) => {
            log::warn!("quiet hours: could not read the setting: {e}");
            true
        }
    }
}

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct QuietStatus {
    pub config: QuietHours,
    pub quiet_now: bool,
}

fn status(c: &Connection) -> QuietStatus {
    let config = load(c);
    QuietStatus { quiet_now: is_quiet(now_local(), &config), config }
}

/// Emitted after the setting changes so the ambient surfaces refresh. Carries `quiet_now`.
#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "core://quiet-changed")]
pub struct QuietChanged(pub bool);

#[tauri::command]
#[specta::specta]
pub async fn quiet_get(state: State<'_, AppState>) -> AppResult<QuietStatus> {
    state.db.call(|c| Ok(status(c))).await
}

#[tauri::command]
#[specta::specta]
pub async fn quiet_set(app: AppHandle, state: State<'_, AppState>, config: QuietHours) -> AppResult<QuietStatus> {
    let cfg = validate(&config)?;
    let out = state
        .db
        .call(move |c| {
            save(c, &cfg)?;
            Ok(status(c))
        })
        .await?;
    let _ = QuietChanged(out.quiet_now).emit(&app);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    /// 2026-10-12 is a Monday.
    fn at(day: u32, h: u32, m: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 10, day).unwrap().and_hms_opt(h, m, 0).unwrap()
    }

    fn school() -> QuietHours {
        QuietHours { enabled: true, ..QuietHours::default() }
    }

    #[test]
    fn disabled_is_never_quiet() {
        assert!(!is_quiet(at(12, 10, 0), &QuietHours { enabled: false, ..QuietHours::default() }));
    }

    #[test]
    fn school_day_window_and_boundaries() {
        let c = school();
        assert!(!is_quiet(at(12, 7, 59), &c));
        assert!(is_quiet(at(12, 8, 0), &c));
        assert!(is_quiet(at(12, 14, 59), &c));
        assert!(!is_quiet(at(12, 15, 0), &c));
        assert!(is_quiet(at(16, 9, 30), &c)); // Friday
    }

    #[test]
    fn weekends_are_not_quiet_by_default() {
        let c = school();
        assert!(!is_quiet(at(17, 10, 0), &c)); // Saturday
        assert!(!is_quiet(at(18, 10, 0), &c)); // Sunday
    }

    #[test]
    fn overnight_window_belongs_to_its_start_day() {
        let c = QuietHours { start: "22:00".into(), end: "07:00".into(), ..school() };
        assert!(is_quiet(at(12, 23, 0), &c)); // Monday night
        assert!(is_quiet(at(13, 6, 59), &c)); // Tuesday early, from Monday
        assert!(!is_quiet(at(13, 7, 0), &c));
        assert!(!is_quiet(at(12, 6, 0), &c)); // Monday early: Sunday not selected
        assert!(is_quiet(at(17, 3, 0), &c)); // Saturday early, from Friday
        assert!(!is_quiet(at(17, 23, 0), &c)); // Saturday night
        assert!(!is_quiet(at(12, 21, 59), &c));
    }

    #[test]
    fn equal_or_bad_times_mean_no_window() {
        assert!(!is_quiet(at(12, 8, 0), &QuietHours { end: "08:00".into(), ..school() }));
        assert!(!is_quiet(at(12, 9, 0), &QuietHours { start: "8am".into(), ..school() }));
    }

    #[test]
    fn only_agents_needing_you_break_through() {
        let c = school();
        let now = at(12, 10, 0);
        assert!(should_notify(NotifyKind::AgentNeedsYou, now, &c));
        assert!(!should_notify(NotifyKind::AgentUpdate, now, &c));
        assert!(!should_notify(NotifyKind::Reminder, now, &c));
        assert!(!should_notify(NotifyKind::Other, now, &c));
        let strict = QuietHours { allow_agents_needing_you: false, ..c };
        assert!(!should_notify(NotifyKind::AgentNeedsYou, now, &strict));
        assert!(should_notify(NotifyKind::Reminder, at(12, 16, 0), &strict));
    }

    #[test]
    fn validate_rejects_bad_input_and_orders_days() {
        let bad = QuietHours { start: "25:00".into(), ..school() };
        assert!(validate(&bad).is_err());
        let bad = QuietHours { days: vec!["funday".into()], ..school() };
        assert!(validate(&bad).is_err());
        let messy = QuietHours { days: vec!["fri".into(), "mon".into(), "fri".into()], ..school() };
        assert_eq!(validate(&messy).unwrap().days, vec!["mon".to_string(), "fri".to_string()]);
    }

    #[test]
    fn load_falls_back_to_default_and_round_trips() {
        let db = crate::core::db::Db::open_in_memory().unwrap();
        db.migrate(&[crate::core::MIGRATIONS]).unwrap();
        db.with(|c| {
            assert_eq!(load(c), QuietHours::default());
            save(c, &school())?;
            assert_eq!(load(c), school());
            c.execute("UPDATE settings SET value = '{\"enabled\":true}' WHERE key = ?1", [KEY])?;
            let partial = load(c);
            assert!(partial.enabled);
            assert_eq!(partial.start, "08:00");
            Ok(())
        })
        .unwrap();
    }
}
