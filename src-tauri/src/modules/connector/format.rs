//! Pure text helpers for the snapshot: US 12-hour clock labels, weekday
//! names, and calendar names that never expose an account address.

use chrono::{DateTime, Datelike, NaiveDate, NaiveTime, Weekday};
use chrono_tz::Tz;

/// "07:45" → "7:45 AM". Anything that is not `HH:MM` gives None.
pub fn hm_12(hm: &str) -> Option<String> {
    let t = NaiveTime::parse_from_str(hm.trim(), "%H:%M").ok()?;
    Some(t.format("%-I:%M %p").to_string())
}

/// A day item's label: "All day", "7:45 AM" or "7:45 AM – 8:30 AM".
pub fn time_label(start: &str, end: &str) -> String {
    match (hm_12(start), hm_12(end)) {
        (Some(s), Some(e)) if s != e => format!("{s} – {e}"),
        (Some(s), _) => s,
        (None, _) => "All day".to_string(),
    }
}

/// "4:30 PM – 5:15 PM" for a timed event in `tz`.
pub fn instant_range_label(start: &DateTime<Tz>, end: &DateTime<Tz>) -> String {
    let s = start.format("%-I:%M %p").to_string();
    let e = end.format("%-I:%M %p").to_string();
    if start.date_naive() == end.date_naive() {
        format!("{s} – {e}")
    } else {
        format!("{s} – {} {e}", end.format("%a %b %-d"))
    }
}

pub fn weekday_name(d: NaiveDate) -> &'static str {
    match d.weekday() {
        Weekday::Mon => "Monday",
        Weekday::Tue => "Tuesday",
        Weekday::Wed => "Wednesday",
        Weekday::Thu => "Thursday",
        Weekday::Fri => "Friday",
        Weekday::Sat => "Saturday",
        Weekday::Sun => "Sunday",
    }
}

/// Google names a primary calendar after the account's address. The snapshot
/// carries calendar names but never an address, so such names are replaced.
pub fn calendar_name(raw: &str, is_primary: bool) -> String {
    let name = raw.trim();
    if name.is_empty() {
        return "Calendar".to_string();
    }
    if name.contains('@') {
        return if is_primary { "Primary calendar".to_string() } else { "Shared calendar".to_string() };
    }
    name.chars().take(MAX_NAME_CHARS).collect()
}

/// Make names unique in order: a second "Primary calendar" becomes "Primary calendar (2)".
pub fn dedupe_names(names: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(names.len());
    for n in names {
        let mut candidate = n.clone();
        let mut i = 2;
        while out.contains(&candidate) {
            candidate = format!("{n} ({i})");
            i += 1;
        }
        out.push(candidate);
    }
    out
}

pub const MAX_NAME_CHARS: usize = 120;
pub const MAX_TEXT_CHARS: usize = 300;

/// Trim and cap free text so one long field cannot blow the size cap.
pub fn clip(s: &str, max: usize) -> String {
    let t = s.trim();
    if t.chars().count() <= max {
        return t.to_string();
    }
    let mut out: String = t.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}
