//! iCalendar feeds and Google Calendar exports → occurrences. The one iCal
//! parser: subscriptions (`ics::sync`) and Study's file import both use it.
//!
//! `lines` unfolds and tokenises the text, `zones` resolves TZIDs (IANA,
//! vendor paths, Windows names, VTIMEZONE, X-WR-TIMEZONE), `values` reads
//! dates, times and durations, `event` reads one VEVENT, and `expand` expands
//! recurrences with the `rrule` crate. This module ties them together:
//! RECURRENCE-ID overrides replace their occurrence, cancelled instances and
//! series are dropped, and multi-day all-day events cover every day they span.

mod event;
pub(crate) mod expand;
mod lines;
mod values;
mod zones;

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::Path;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use chrono_tz::Tz;

use crate::core::day;
use crate::core::error::{AppError, AppResult};

pub use lines::{decode, unescape};
pub use values::Stamp;

use event::Vevent;
use expand::Matcher;

/// A multi-day all-day event (a holiday, exam week) covers at most this many days.
pub const MAX_ALL_DAY_SPAN: i64 = 62;

const MAX_BYTES: u64 = 64 * 1024 * 1024;

/// Read an `.ics` file, or every `.ics` inside Google's export `.zip`.
pub fn read_calendar_text(path: &Path) -> AppResult<String> {
    let meta = std::fs::metadata(path)?;
    if meta.len() > MAX_BYTES {
        return Err(AppError::invalid("that file is larger than 64 MB, which is not a calendar export"));
    }
    let is_zip = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    if !is_zip {
        return Ok(decode(&std::fs::read(path)?));
    }
    let mut archive = zip::ZipArchive::new(std::fs::File::open(path)?)
        .map_err(|e| AppError::invalid(format!("could not open the zip: {e}")))?;
    let mut texts = Vec::new();
    let mut total = 0u64;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| AppError::invalid(format!("bad zip entry: {e}")))?;
        // zip 9 reports names it can't decode as errors; such entries aren't calendars.
        if !entry.name().is_ok_and(|n| n.to_ascii_lowercase().ends_with(".ics")) {
            continue;
        }
        total += entry.size();
        if total > MAX_BYTES {
            return Err(AppError::invalid("the calendars inside that zip add up to more than 64 MB"));
        }
        let mut buf = Vec::new();
        entry.by_ref().take(MAX_BYTES).read_to_end(&mut buf)?;
        texts.push(decode(&buf));
    }
    if texts.is_empty() {
        return Err(AppError::invalid("that zip has no .ics calendars in it"));
    }
    Ok(texts.join("\n"))
}

/// One occurrence, named by its series UID and its original start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IcsEvent {
    pub uid: String,
    /// The occurrence's original start ([`Stamp::key`]): stable across syncs,
    /// and kept when a RECURRENCE-ID override moves the instance.
    pub key: String,
    pub start: Stamp,
    /// Whole days for all-day events, else the timed length.
    pub length: Duration,
    pub title: String,
    pub location: String,
}

impl IcsEvent {
    pub fn all_day(&self) -> bool {
        self.start.is_date()
    }

    /// For an all-day event: its first day and the day after its last.
    pub fn days(&self) -> Option<(NaiveDate, NaiveDate)> {
        let Stamp::Date(first) = self.start else { return None };
        Some((first, day::shift(first, self.length.num_days().clamp(1, MAX_ALL_DAY_SPAN))))
    }

    /// Start and end instants; all-day events run midnight to midnight in `tz`.
    pub fn bounds(&self, tz: Tz) -> (DateTime<Utc>, DateTime<Utc>) {
        match self.days() {
            Some((first, end)) => (values::midnight(first, tz), values::midnight(end, tz)),
            None => {
                let start = self.start.instant(tz);
                (start, start + self.length)
            }
        }
    }

    /// Whether any part of it falls on the local days `[from, to]`.
    pub fn overlaps(&self, tz: Tz, from: NaiveDate, to: NaiveDate) -> bool {
        let (lo, hi) = (values::midnight(from, tz), values::midnight(day::shift(to, 1), tz));
        let (start, end) = self.bounds(tz);
        start < hi && (end > lo || start >= lo)
    }
}

/// Whether `s` starts on or before the local day `stop`.
fn starts_by(s: &Stamp, tz: Tz, stop: NaiveDate) -> bool {
    match s {
        Stamp::Date(d) => *d <= stop,
        _ => s.instant(tz).with_timezone(&tz).date_naive() <= stop,
    }
}

/// Loose expansion bounds (callers filter precisely): a window's edges, or
/// everything up to `stop`.
fn reach(ev: &Vevent, tz: Tz, window: Option<(NaiveDate, NaiveDate)>, stop: NaiveDate) -> (Option<DateTime<Utc>>, DateTime<Utc>) {
    let slack = Duration::days(2);
    match window {
        Some((from, to)) => {
            (Some(values::midnight(from, tz) - ev.length - slack), values::midnight(day::shift(to, 1), tz) + slack)
        }
        None => (None, values::midnight(day::shift(stop, 1), tz) + slack),
    }
}

/// Occurrences of every VEVENT. With a window, series expand across it and
/// only events touching it are returned. Without one (a file import), series
/// expand up to the last non-recurring day in the file, or only their first
/// occurrence when there is none.
fn collect(text: &str, tz: Tz, window: Option<(NaiveDate, NaiveDate)>) -> Vec<IcsEvent> {
    let root = lines::parse(text);
    let zones = zones::Zones::new(&root, tz);
    let mut components = Vec::new();
    root.find_all("VEVENT", &mut components);
    let all: Vec<Vevent> = components.iter().filter_map(|c| event::read(c, &zones, tz)).collect();
    let (overrides, masters): (Vec<&Vevent>, Vec<&Vevent>) = all.iter().partition(|e| e.recurrence_id.is_some());

    let mut replaced: HashMap<&str, Vec<Stamp>> = HashMap::new();
    for o in overrides.iter().copied() {
        if let Some(rid) = o.recurrence_id {
            replaced.entry(o.uid.as_str()).or_default().push(rid);
        }
    }
    let cancelled: HashSet<&str> = masters.iter().filter(|m| m.cancelled).map(|m| m.uid.as_str()).collect();
    let last_plain = all.iter().filter(|e| !e.cancelled && !e.recurs()).map(|e| e.start.own_date()).max();
    let make = |e: &Vevent, key: String, start: Stamp| IcsEvent {
        uid: e.uid.clone(),
        key,
        start,
        length: e.length,
        title: e.title.clone(),
        location: e.location.clone(),
    };

    let mut out = Vec::new();
    for m in masters.iter().copied().filter(|m| !m.cancelled) {
        if !m.recurs() {
            out.push(make(m, m.start.key(), m.start));
            continue;
        }
        let stop = last_plain.unwrap_or_else(|| m.start.own_date());
        let (after, before) = reach(m, tz, window, stop);
        let moved = Matcher::new(replaced.get(m.uid.as_str()).into_iter().flatten());
        for s in expand::occurrences(m, after, before) {
            if moved.hits(&s) || (window.is_none() && !starts_by(&s, tz, stop)) {
                continue;
            }
            out.push(make(m, s.key(), s));
        }
    }
    for o in overrides.iter().copied().filter(|o| !o.cancelled && !cancelled.contains(o.uid.as_str())) {
        if let Some(rid) = o.recurrence_id {
            out.push(make(o, rid.key(), o.start));
        }
    }
    if let Some((from, to)) = window {
        out.retain(|e| e.overlaps(tz, from, to));
    }
    out.sort_by(|a, b| (a.bounds(tz).0, &a.title).cmp(&(b.bounds(tz).0, &b.title)));
    out
}

/// Parse an exported calendar file: every occurrence, recurring series
/// repeating up to the last non-recurring day in the file.
pub fn parse_file(text: &str, tz: Tz) -> Vec<IcsEvent> {
    collect(text, tz, None)
}

/// Parse a subscribed feed: every occurrence touching the local days
/// `[from, to]` in `tz`, including those of series that began long before.
pub fn parse_events(text: &str, tz: Tz, from: NaiveDate, to: NaiveDate) -> Vec<IcsEvent> {
    collect(text, tz, Some((from, to)))
}

#[cfg(test)]
mod tests_parts;
