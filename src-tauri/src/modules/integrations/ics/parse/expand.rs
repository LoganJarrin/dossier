//! Recurrence expansion with the `rrule` crate (RFC 5545 RRULE: every FREQ,
//! INTERVAL, COUNT, UNTIL, BYDAY with ordinals, BYMONTHDAY, BYMONTH,
//! BYSETPOS, …), plus RDATE, EXDATE and RECURRENCE-ID overrides.
//!
//! Expansion is always bounded: it scans at most [`MAX_SCAN`] occurrences of a
//! rule, keeps at most [`MAX_PER_SERIES`] of them, and stops past `before`.

use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use rrule::{RRule, Unvalidated};

use super::event::Vevent;
use super::values::{local_to_utc, Stamp};

/// Occurrences kept per series.
pub const MAX_PER_SERIES: usize = 2_000;
/// Occurrences looked at per rule, in or out of range (a daily series that
/// began in 1900 still reaches today).
pub const MAX_SCAN: usize = 50_000;

/// RRULE parts the `rrule` crate understands; anything else (X-names,
/// RSCALE, SKIP) is dropped instead of failing the whole rule.
const KNOWN_PARTS: &[&str] = &[
    "FREQ", "COUNT", "INTERVAL", "BYSECOND", "BYMINUTE", "BYHOUR", "BYDAY", "BYMONTHDAY", "BYYEARDAY", "BYWEEKNO",
    "BYMONTH", "BYSETPOS", "WKST",
];

/// Days and instants an occurrence is matched against (EXDATE, RECURRENCE-ID).
#[derive(Debug, Default)]
pub struct Matcher {
    keys: HashSet<String>,
    /// Days named by DATE-form values: they remove any occurrence on that day.
    whole_days: HashSet<NaiveDate>,
    /// Days of timed values: they remove an all-day occurrence on that day.
    timed_days: HashSet<NaiveDate>,
}

impl Matcher {
    pub fn new<'a>(stamps: impl IntoIterator<Item = &'a Stamp>) -> Self {
        let mut m = Matcher::default();
        for s in stamps {
            m.keys.insert(s.key());
            let days = if s.is_date() { &mut m.whole_days } else { &mut m.timed_days };
            days.insert(s.own_date());
        }
        m
    }

    /// Same instant or day, or the other form (date vs time) on the same day.
    pub fn hits(&self, s: &Stamp) -> bool {
        let day = s.own_date();
        self.keys.contains(&s.key()) || self.whole_days.contains(&day) || (s.is_date() && self.timed_days.contains(&day))
    }
}

/// The rule without UNTIL and unknown parts, and the raw UNTIL value.
fn split_rule(rule: &str) -> (String, Option<String>) {
    let rule = rule.trim();
    let rule = rule.strip_prefix("RRULE:").unwrap_or(rule);
    let mut until = None;
    let mut kept = Vec::new();
    for part in rule.split(';') {
        let Some((k, v)) = part.split_once('=') else { continue };
        let (k, v) = (k.trim().to_ascii_uppercase(), v.trim());
        if v.is_empty() {
            continue;
        }
        if k == "UNTIL" {
            until = Some(v.to_string());
        } else if KNOWN_PARTS.contains(&k.as_str()) {
            kept.push(format!("{k}={}", v.to_ascii_uppercase()));
        }
    }
    (kept.join(";"), until)
}

/// UNTIL as an instant, read the way the series start is: a date means the
/// end of that day, a time without `Z` is in the start's zone.
fn until_instant(raw: &str, start: &Stamp) -> Option<DateTime<Utc>> {
    let raw = raw.trim();
    let date = NaiveDate::parse_from_str(raw.get(..8)?, "%Y%m%d").ok()?;
    let is_date = raw.len() == 8 || !raw.contains('T');
    if let (true, Stamp::Date(_)) = (is_date, start) {
        return Some(local_to_utc(date.and_time(NaiveTime::MIN), chrono_tz::UTC));
    }
    let local = if is_date {
        date.and_hms_opt(23, 59, 59)?
    } else {
        NaiveDateTime::parse_from_str(raw.trim_end_matches(['Z', 'z']), "%Y%m%dT%H%M%S").ok()?
    };
    let zone = match start {
        Stamp::Zoned(_, z) if !raw.ends_with(['Z', 'z']) => *z,
        _ => chrono_tz::UTC,
    };
    Some(local_to_utc(local, zone))
}

/// One RRULE's occurrences in `[after, before]`. A rule the crate rejects
/// yields nothing (the series start is still kept by the caller).
fn expand_rule(start: &Stamp, rule: &str, after: Option<DateTime<Utc>>, before: DateTime<Utc>) -> Vec<Stamp> {
    let (clean, until_raw) = split_rule(rule);
    let parsed: RRule<Unvalidated> = match clean.parse() {
        Ok(r) => r,
        Err(e) => {
            log::warn!("ics: skipping an RRULE the parser rejected ({clean}): {e}");
            return Vec::new();
        }
    };
    let dt_start = start.to_rrule();
    let parsed = match until_raw.as_deref().and_then(|u| until_instant(u, start)) {
        Some(u) if u < dt_start.with_timezone(&Utc) => return Vec::new(),
        Some(u) => parsed.until(u.with_timezone(&rrule::Tz::UTC)),
        None => parsed,
    };
    let set = match parsed.build(dt_start) {
        Ok(s) => s.limit(),
        Err(e) => {
            log::warn!("ics: skipping an invalid RRULE ({clean}): {e}");
            return Vec::new();
        }
    };
    let mut out = Vec::new();
    for dt in (&set).into_iter().take(MAX_SCAN) {
        let at = dt.with_timezone(&Utc);
        if at > before {
            break;
        }
        if after.is_some_and(|a| at < a) {
            continue;
        }
        out.push(start.like(&dt));
        if out.len() >= MAX_PER_SERIES {
            break;
        }
    }
    out
}

/// Every start of `ev` between `after` and `before` (loosely: callers filter
/// precisely), with the series start, RDATEs, and minus EXDATEs. The series
/// start is always an occurrence (RFC 5545 §3.8.5.3), even when outside.
pub fn occurrences(ev: &Vevent, after: Option<DateTime<Utc>>, before: DateTime<Utc>) -> Vec<Stamp> {
    let mut all = vec![ev.start];
    for rule in &ev.rules {
        all.extend(expand_rule(&ev.start, rule, after, before));
    }
    all.extend(ev.rdates.iter().copied());
    let excluded = Matcher::new(&ev.exdates);
    let mut seen = HashSet::new();
    all.into_iter()
        .filter(|s| !excluded.hits(s))
        .filter(|s| seen.insert(s.key()))
        .take(MAX_PER_SERIES + 1)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_are_cleaned_before_parsing() {
        let (clean, until) = split_rule("RRULE:FREQ=monthly;X-FOO=1;BYDAY=2TU;UNTIL=20270101T000000Z;;");
        assert_eq!(clean, "FREQ=MONTHLY;BYDAY=2TU");
        assert_eq!(until.as_deref(), Some("20270101T000000Z"));
    }

    #[test]
    fn until_follows_the_start_form() {
        let day = Stamp::Date(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
        assert_eq!(until_instant("20260301", &day).unwrap().to_rfc3339(), "2026-03-01T00:00:00+00:00");
        let la = chrono_tz::America::Los_Angeles;
        let timed = Stamp::Zoned(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap().and_hms_opt(9, 0, 0).unwrap(), la);
        assert_eq!(until_instant("20260301", &timed).unwrap().to_rfc3339(), "2026-03-02T07:59:59+00:00");
        assert_eq!(until_instant("20260301T170000Z", &timed).unwrap().to_rfc3339(), "2026-03-01T17:00:00+00:00");
        assert_eq!(until_instant("20260301T090000", &timed).unwrap().to_rfc3339(), "2026-03-01T17:00:00+00:00");
        assert!(until_instant("garbage", &timed).is_none());
    }
}
