//! Where the school timetable comes from. When a synced Google calendar or an
//! iCal subscription is chosen in Settings (and integrations still knows it), its events are read
//! live from `integrations_events` and mapped onto the imported-event shape;
//! otherwise the imported `.ics`/`.zip` file is used, as before.

use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Tz;
use rusqlite::Connection;

use super::calendar::CalEvent;
use super::settings::{self, SchoolCalendar};
use super::store::{self, ImportStatus};
use crate::core::day;
use crate::core::error::{AppError, AppResult};
use crate::modules::integrations::calendars::{store as integrations_repo, CalendarSync, EventRow};
use crate::core::time::fmt_utc;

/// A multi-day all-day event (a holiday, exam week) repeats on at most this many days.
const MAX_ALL_DAY_SPAN: i64 = super::ics::MAX_ALL_DAY_SPAN;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Google(SchoolCalendar, CalendarSync),
    Imported,
}

/// A chosen calendar is used only while integrations still lists it (the
/// account may have been disconnected); otherwise fall back to the import.
pub fn select(chosen: Option<SchoolCalendar>, known: Option<CalendarSync>) -> Source {
    match (chosen, known) {
        (Some(cal), Some(sync)) => Source::Google(cal, sync),
        _ => Source::Imported,
    }
}

pub fn current(c: &Connection) -> AppResult<Source> {
    let chosen = settings::school_calendar(c);
    let known = match &chosen {
        Some(cal) => integrations_repo::calendar_sync(c, &cal.account, &cal.calendar_id)?,
        None => None,
    };
    Ok(select(chosen, known))
}

fn local(instant: &str, tz: Tz) -> Option<NaiveDateTime> {
    DateTime::parse_from_rfc3339(instant).ok().map(|d| d.with_timezone(&tz).naive_local())
}

/// Map one synced event onto the imported shape in `tz`. Timed events land on
/// their local start day; one that runs past local midnight ends at 23:59.
/// All-day events repeat on each local day of `[start_day, end_day)`.
pub fn map_row(row: &EventRow, tz: Tz) -> Vec<CalEvent> {
    let title = row.title.clone();
    let location = row.location.clone().unwrap_or_default();
    if row.all_day {
        let Some(first) = row.start_day.as_deref().and_then(day::parse) else { return Vec::new() };
        let end = row.end_day.as_deref().and_then(day::parse).filter(|e| *e > first);
        let span = end.map(|e| day::days_between(first, e)).unwrap_or(1).clamp(1, MAX_ALL_DAY_SPAN);
        return (0..span)
            .map(|i| CalEvent {
                day: day::fmt(day::shift(first, i)),
                start: String::new(),
                end: String::new(),
                title: title.clone(),
                location: location.clone(),
            })
            .collect();
    }
    let (Some(start), Some(finish)) = (local(&row.start_at, tz), local(&row.end_at, tz)) else { return Vec::new() };
    let end = if finish.date() > start.date() { "23:59".to_string() } else { finish.format("%H:%M").to_string() };
    vec![CalEvent { day: day::fmt(start.date()), start: start.format("%H:%M").to_string(), end, title, location }]
}

/// Local midnight of `day` in `tz` as stored UTC text (a DST gap moves it later).
pub(crate) fn midnight_utc(day: NaiveDate, tz: Tz) -> String {
    let at = |h| day.and_hms_opt(h, 0, 0).and_then(|n| tz.from_local_datetime(&n).earliest());
    match at(0).or_else(|| at(1)) {
        Some(t) => fmt_utc(t.with_timezone(&Utc)),
        None => fmt_utc(Utc.from_utc_datetime(&day.and_hms_opt(0, 0, 0).unwrap_or_default())),
    }
}

fn google_events(c: &Connection, cal: &SchoolCalendar, from: &str, to: &str) -> AppResult<Vec<CalEvent>> {
    let bad = || AppError::Internal(format!("school calendar range {from}…{to}"));
    let (f, t) = (day::parse(from).ok_or_else(bad)?, day::parse(to).ok_or_else(bad)?);
    let tz = settings::effective_timezone(c);
    let (from_utc, to_utc) = (midnight_utc(f, tz), midnight_utc(day::shift(t, 1), tz));
    let rows = integrations_repo::calendar_events(c, &cal.account, &cal.calendar_id, (&from_utc, &to_utc), (from, to))?;
    let mut out: Vec<CalEvent> = rows
        .iter()
        .flat_map(|r| map_row(r, tz))
        .filter_map(|e| store::clean_event(&e))
        .filter(|e| e.day.as_str() >= from && e.day.as_str() <= to)
        .collect();
    out.sort_by(|a, b| (&a.day, &a.start, &a.title).cmp(&(&b.day, &b.start, &b.title)));
    Ok(out)
}

/// School events in `[from, to]` (local days), ordered by day then start.
pub fn events(c: &Connection, from: &str, to: &str) -> AppResult<Vec<CalEvent>> {
    match current(c)? {
        Source::Google(cal, _) => google_events(c, &cal, from, to),
        Source::Imported => store::imported_events(c, from, to),
    }
}

/// The last local day the sync window fully covers ("synced through").
fn synced_through(sync: &CalendarSync, tz: Tz) -> String {
    sync.synced_to
        .as_deref()
        .and_then(|s| local(s, tz))
        .map(|t| day::fmt(day::shift(t.date(), -1)))
        .unwrap_or_default()
}

fn local_day(instant: Option<&str>, tz: Tz) -> String {
    instant.and_then(|s| local(s, tz)).map(|t| day::fmt(t.date())).unwrap_or_default()
}

/// The last day the school calendar speaks for: a weekday without classes on
/// or before it reads as "no school". Empty when nothing is known yet.
pub fn last_day(c: &Connection) -> AppResult<String> {
    match current(c)? {
        Source::Google(_, sync) => Ok(synced_through(&sync, settings::effective_timezone(c))),
        Source::Imported => store::last_imported_day(c),
    }
}

/// Where the school calendar comes from and how far it reaches.
pub fn status(c: &Connection, today: NaiveDate) -> AppResult<Option<ImportStatus>> {
    let (cal, sync) = match current(c)? {
        Source::Google(cal, sync) => (cal, sync),
        Source::Imported => return store::import_status(c, today),
    };
    let tz = settings::effective_timezone(c);
    let first_day = local_day(sync.synced_from.as_deref(), tz);
    let last_day = synced_through(&sync, tz);
    let event_count = if first_day.is_empty() || last_day.is_empty() || last_day < first_day {
        0
    } else {
        google_events(c, &cal, &first_day, &last_day)?.len() as i64
    };
    let source = if cal.account == crate::modules::integrations::ics::ACCOUNT { "ical-url" } else { "google" };
    Ok(Some(ImportStatus {
        source: source.into(),
        file_name: sync.name,
        account: cal.account,
        imported_on: local_day(sync.synced_at.as_deref(), tz),
        timezone: tz.name().to_string(),
        event_count,
        stale: !last_day.is_empty() && day::fmt(today) > last_day,
        first_day,
        last_day,
    }))
}

#[cfg(test)]
#[path = "school_source_tests.rs"]
mod tests;
