//! One VEVENT read into plain values: identity, start, length, recurrence
//! parts, and display text.

use chrono::Duration;
use chrono_tz::Tz;

use super::lines::{unescape, Component};
use super::values::{parse_duration, parse_list, parse_prop, Stamp};
use super::zones::Zones;
use super::MAX_ALL_DAY_SPAN;
use crate::core::text::fnv1a_hex;

#[derive(Debug, Clone)]
pub struct Vevent {
    /// The feed's UID, or a hash of the summary and start when it has none.
    pub uid: String,
    /// Set on a modified (or cancelled) instance of a series.
    pub recurrence_id: Option<Stamp>,
    pub cancelled: bool,
    pub start: Stamp,
    /// Whole days for all-day events (at least one), else the timed length.
    pub length: Duration,
    pub rules: Vec<String>,
    pub rdates: Vec<Stamp>,
    pub exdates: Vec<Stamp>,
    pub title: String,
    pub location: String,
}

impl Vevent {
    pub fn recurs(&self) -> bool {
        !self.rules.is_empty() || !self.rdates.is_empty()
    }
}

fn all_day_length(c: &Component, start: Stamp, zones: &Zones) -> Duration {
    let days = match (c.prop("DTEND").and_then(|p| parse_prop(p, zones)), c.prop("DURATION")) {
        (Some(end), _) => (end.own_date() - start.own_date()).num_days(),
        (None, Some(d)) => parse_duration(&d.value).map(|d| (d.num_seconds() + 86_399) / 86_400).unwrap_or(1),
        (None, None) => 1,
    };
    Duration::days(days.clamp(1, MAX_ALL_DAY_SPAN))
}

fn timed_length(c: &Component, start: Stamp, zones: &Zones, tz: Tz) -> Duration {
    let span = match (c.prop("DTEND").and_then(|p| parse_prop(p, zones)), c.prop("DURATION")) {
        (Some(end), _) => end.instant(tz) - start.instant(tz),
        (None, Some(d)) => parse_duration(&d.value).unwrap_or_else(Duration::zero),
        (None, None) => Duration::zero(),
    };
    span.max(Duration::zero()).min(Duration::days(MAX_ALL_DAY_SPAN))
}

fn text(c: &Component, name: &str) -> String {
    unescape(c.value(name)).trim().to_string()
}

/// `None` when the event has no usable DTSTART.
pub fn read(c: &Component, zones: &Zones, tz: Tz) -> Option<Vevent> {
    let start_prop = c.prop("DTSTART")?;
    let start = parse_prop(start_prop, zones)?;
    let length = if start.is_date() { all_day_length(c, start, zones) } else { timed_length(c, start, zones, tz) };
    let title = Some(text(c, "SUMMARY")).filter(|t| !t.is_empty()).unwrap_or_else(|| "(no title)".into());
    let uid = match c.value("UID") {
        "" => fnv1a_hex(&format!("{}\u{1f}{}", title, start_prop.value)),
        uid => uid.to_string(),
    };
    Some(Vevent {
        uid,
        recurrence_id: c.prop("RECURRENCE-ID").and_then(|p| parse_prop(p, zones)),
        cancelled: c.value("STATUS").eq_ignore_ascii_case("CANCELLED"),
        start,
        length,
        rules: c.props_named("RRULE").map(|p| p.value.trim().to_string()).filter(|r| !r.is_empty()).collect(),
        rdates: c.props_named("RDATE").flat_map(|p| parse_list(p, zones)).collect(),
        exdates: c.props_named("EXDATE").flat_map(|p| parse_list(p, zones)).collect(),
        title,
        location: text(c, "LOCATION"),
    })
}
