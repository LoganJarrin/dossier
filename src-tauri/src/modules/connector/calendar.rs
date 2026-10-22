//! Calendar sections of the snapshot, read through `integrations::calendars`
//! (`list_calendars`, `visible_events`). Only calendar names leave Dossier:
//! accounts, calendar ids, meeting links, event links and attendee details
//! are dropped, and names that are addresses are replaced.

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;
use rusqlite::Connection;

use super::format::{self, clip, MAX_TEXT_CHARS};
use super::model::{CalendarEvent, CalendarEvents, CalendarList};
use crate::core::error::AppResult;
use crate::modules::integrations::calendars::{store as calendars, CalendarInfo, Source, VisibleEvent};
use crate::core::time::fmt_utc;
use crate::core::day;

/// Days before today that `calendar_events` reaches back.
pub const PAST_DAYS: i64 = 7;
/// Days after today that `calendar_events` reaches forward.
pub const AHEAD_DAYS: i64 = 62;
pub const MAX_EVENTS: usize = 2000;

/// Calendar key → display name, for every known calendar (visible or not).
pub struct Names {
    by_key: HashMap<(String, String), String>,
    pub visible: Vec<String>,
}

fn key_of(account: &str, calendar_id: &str) -> (String, String) {
    (account.to_string(), calendar_id.to_string())
}

pub fn names(cals: &[CalendarInfo]) -> Names {
    let raw: Vec<String> = cals.iter().map(|c| format::calendar_name(&c.name, c.is_primary)).collect();
    let unique = format::dedupe_names(&raw);
    let by_key = cals.iter().zip(unique.iter()).map(|(c, n)| (key_of(&c.account, &c.calendar_id), n.clone())).collect();
    let visible = cals.iter().zip(unique).filter(|(c, _)| c.visible).map(|(_, n)| n).collect();
    Names { by_key, visible }
}

fn event_calendar(names: &Names, e: &VisibleEvent) -> String {
    if let Some(n) = names.by_key.get(&key_of(&e.row.account, &e.row.calendar_id)) {
        return n.clone();
    }
    match e.row.source {
        Source::Calcom => e.calendar_name.clone(),
        _ => format::calendar_name(&e.calendar_name, false),
    }
}

/// Local midnight of `day` in `tz` as a UTC instant.
pub fn local_midnight(day: NaiveDate, tz: Tz) -> DateTime<Utc> {
    let naive = day.and_hms_opt(0, 0, 0).unwrap_or_default();
    match tz.from_local_datetime(&naive).earliest() {
        Some(dt) => dt.with_timezone(&Utc),
        None => Utc.from_utc_datetime(&naive),
    }
}

/// The `[from, to]` local days covered for `today`.
pub fn window(today: NaiveDate) -> (NaiveDate, NaiveDate) {
    (day::shift(today, -PAST_DAYS), day::shift(today, AHEAD_DAYS))
}

/// Map one visible event (never cancelled) onto the wire shape in `tz`. Unreadable events give None.
pub fn map_event(e: &VisibleEvent, calendar: String, tz: Tz) -> Option<CalendarEvent> {
    let start = DateTime::parse_from_rfc3339(&e.row.start_at).ok()?.with_timezone(&tz);
    let end = DateTime::parse_from_rfc3339(&e.row.end_at).ok()?.with_timezone(&tz);
    let (date, end_date, time_label) = if e.row.all_day {
        let first = e.row.start_day.as_deref().and_then(day::parse).unwrap_or(start.date_naive());
        // Stored end days are exclusive.
        let last = e
            .row
            .end_day
            .as_deref()
            .and_then(day::parse)
            .map(|d| day::shift(d, -1))
            .filter(|d| *d >= first)
            .unwrap_or(first);
        (day::fmt(first), day::fmt(last), "All day".to_string())
    } else {
        (day::fmt(start.date_naive()), day::fmt(end.date_naive()), format::instant_range_label(&start, &end))
    };
    Some(CalendarEvent {
        calendar,
        title: clip(&e.row.title, MAX_TEXT_CHARS),
        all_day: e.row.all_day,
        date,
        end_date,
        start: start.to_rfc3339(),
        end: end.to_rfc3339(),
        time_label,
        location: e.row.location.as_deref().map(|l| clip(l, MAX_TEXT_CHARS)).filter(|l| !l.is_empty()),
        status: e.row.status.clone(),
    })
}

pub fn build(c: &Connection, today: NaiveDate, tz: Tz) -> AppResult<(CalendarList, CalendarEvents)> {
    let names = names(&calendars::list_calendars(c)?);
    let (from, to) = window(today);
    let rows = calendars::visible_events(c, &fmt_utc(local_midnight(from, tz)), &fmt_utc(local_midnight(day::shift(to, 1), tz)))?;
    let mapped: Vec<CalendarEvent> =
        rows.iter().filter_map(|e| map_event(e, event_calendar(&names, e), tz)).collect();
    let truncated = mapped.len() > MAX_EVENTS;
    let events = mapped.into_iter().take(MAX_EVENTS).collect();
    Ok((
        CalendarList { calendars: names.visible },
        CalendarEvents { from: day::fmt(from), to: day::fmt(to), events, truncated },
    ))
}
