//! Study's view of iCal: occurrences from the shared parser
//! (`integrations::ics::parse`) as imported-event rows.

use chrono::NaiveDate;
use chrono_tz::Tz;

use super::calendar::CalEvent;
use crate::core::day;

pub use crate::modules::integrations::ics::parse::{read_calendar_text, IcsEvent, MAX_ALL_DAY_SPAN};
#[cfg(test)]
use crate::modules::integrations::ics::parse::{decode, parse_events};

/// The imported-event shape: one row per day for all-day events; timed
/// events on their local start day, ending 23:59 if they run past midnight.
pub fn to_cal_events(e: &IcsEvent, tz: Tz) -> Vec<CalEvent> {
    let row = |day: NaiveDate, start: String, end: String| CalEvent {
        day: day::fmt(day),
        start,
        end,
        title: e.title.clone(),
        location: e.location.clone(),
    };
    if let Some((first, end)) = e.days() {
        return (0..day::days_between(first, end)).map(|i| row(day::shift(first, i), String::new(), String::new())).collect();
    }
    let (start, end) = e.bounds(tz);
    let (start, end) = (start.with_timezone(&tz).naive_local(), end.with_timezone(&tz).naive_local());
    let finish = if end.date() > start.date() { "23:59".to_string() } else { end.format("%H:%M").to_string() };
    vec![row(start.date(), start.format("%H:%M").to_string(), finish)]
}

/// Parse an exported calendar file into imported-event rows in `tz`.
/// Recurring series repeat up to the last non-recurring day in the file.
pub fn parse_ics(text: &str, tz: Tz) -> Vec<CalEvent> {
    let parsed = crate::modules::integrations::ics::parse::parse_file(text, tz);
    let mut rows: Vec<CalEvent> = parsed.iter().flat_map(|e| to_cal_events(e, tz)).collect();
    rows.sort_by(|a, b| (&a.day, &a.start, &a.title).cmp(&(&b.day, &b.start, &b.title)));
    rows
}

#[cfg(test)]
mod tests_basic;
#[cfg(test)]
mod tests_recur;
