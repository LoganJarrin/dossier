//! Day arithmetic on `YYYY-MM-DD` strings. Calendar days have no timezone, so a
//! daylight-saving boundary can never turn a seven-day window into six.

use chrono::{Datelike, Duration, NaiveDate, Weekday};

pub fn parse(s: &str) -> Option<NaiveDate> {
    let b = s.as_bytes();
    let shaped = b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
    if !shaped {
        return None;
    }
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

pub fn fmt(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

/// Whole days from `from` to `to`; negative when `to` is earlier.
pub fn days_between(from: NaiveDate, to: NaiveDate) -> i64 {
    (to - from).num_days()
}

/// String form of [`days_between`]; unparseable input reads as 0.
pub fn days_between_str(from: &str, to: &str) -> i64 {
    match (parse(from), parse(to)) {
        (Some(a), Some(b)) => days_between(a, b),
        _ => 0,
    }
}

pub fn shift(d: NaiveDate, delta: i64) -> NaiveDate {
    d + Duration::days(delta)
}

/// The `count` days ending at `today`, oldest first.
#[cfg(test)]
pub fn last_n_days(count: i64, today: NaiveDate) -> Vec<NaiveDate> {
    (0..count).map(|i| shift(today, i - count + 1)).collect()
}

/// ISO-8601 week key `YYYY-Www`; early January can belong to last year's W52/W53.
pub fn iso_week_key(d: NaiveDate) -> String {
    let w = d.iso_week();
    format!("{}-W{:02}", w.year(), w.week())
}

/// Monday of the ISO week a key names, if that week exists.
pub fn monday_of_week_key(key: &str) -> Option<NaiveDate> {
    let (year, week) = key.split_once("-W")?;
    if year.len() != 4 || week.len() != 2 {
        return None;
    }
    NaiveDate::from_isoywd_opt(year.parse().ok()?, week.parse().ok()?, Weekday::Mon)
}

pub fn monday_of(d: NaiveDate) -> NaiveDate {
    shift(d, -(d.weekday().num_days_from_monday() as i64))
}

/// 0 = Sunday … 6 = Saturday, matching JavaScript's `getDay()`.
pub fn dow_sun0(d: NaiveDate) -> u32 {
    d.weekday().num_days_from_sunday()
}

pub fn is_weekend(d: NaiveDate) -> bool {
    matches!(d.weekday(), Weekday::Sat | Weekday::Sun)
}

/// A Monday-start calendar week. Construct with [`WeekRange::containing`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeekRange {
    pub monday: NaiveDate,
    pub sunday: NaiveDate,
}

impl WeekRange {
    /// The week that holds `day` (any weekday maps to its Monday).
    pub fn containing(day: NaiveDate) -> Self {
        let back = i64::from(day.weekday().num_days_from_monday());
        let monday = day - Duration::days(back);
        Self { monday, sunday: monday + Duration::days(6) }
    }

    pub fn prev(&self) -> Self {
        Self::containing(self.monday - Duration::days(7))
    }

    pub fn next(&self) -> Self {
        Self::containing(self.monday + Duration::days(7))
    }

    /// Monday through Sunday, in order.
    #[cfg(test)]
    pub fn days(&self) -> Vec<NaiveDate> {
        (0..7).map(|i| self.monday + Duration::days(i)).collect()
    }

    pub fn contains(&self, day: NaiveDate) -> bool {
        day >= self.monday && day <= self.sunday
    }

    /// `[local midnight Monday, local midnight next Monday)` as UTC RFC 3339
    /// text, for comparing against instants stored by other modules.
    pub fn utc_bounds(&self) -> (String, String) {
        (super::time::local_midnight_utc(self.monday), super::time::local_midnight_utc(self.next().monday))
    }

    /// ISO week key (`2026-W41`), the key Study's own weekly review uses.
    pub fn iso_week(&self) -> String {
        iso_week_key(self.monday)
    }

    /// `today` pulled into this week: Monday for a future week, Sunday for a past one.
    pub fn clamp(&self, today: NaiveDate) -> NaiveDate {
        today.clamp(self.monday, self.sunday)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        parse(s).unwrap()
    }

    #[test]
    fn parse_rejects_bad_shapes_and_impossible_days() {
        assert!(parse("2026-02-30").is_none());
        assert!(parse("2026-2-3").is_none());
        assert!(parse("2026-10-06").is_some());
        assert!(parse("2024-02-29").is_some());
    }

    #[test]
    fn iso_week_keys_follow_thursday_rule() {
        assert_eq!(iso_week_key(d("2026-10-06")), "2026-W41");
        assert_eq!(iso_week_key(d("2027-01-01")), "2026-W53");
        assert_eq!(iso_week_key(d("2025-12-29")), "2026-W01");
        assert_eq!(iso_week_key(d("2026-01-04")), "2026-W01");
    }

    #[test]
    fn week_key_round_trips_to_monday() {
        assert_eq!(monday_of_week_key("2026-W41"), Some(d("2026-10-05")));
        assert_eq!(monday_of_week_key("2025-W53"), None);
        assert_eq!(monday_of(d("2026-10-11")), d("2026-10-05"));
    }

    #[test]
    fn day_math() {
        assert_eq!(days_between(d("2026-10-06"), d("2026-12-15")), 70);
        assert_eq!(days_between_str("2026-10-06", "2026-10-01"), -5);
        let week = last_n_days(7, d("2026-03-03"));
        assert_eq!(fmt(week[0]), "2026-02-25");
        assert_eq!(week.len(), 7);
        assert_eq!(dow_sun0(d("2026-10-04")), 0);
        assert!(is_weekend(d("2026-10-10")));
    }

    #[test]
    fn any_day_maps_to_its_monday() {
        // 2026-10-12 is a Monday.
        for day in ["2026-10-12", "2026-10-14", "2026-10-18"] {
            let w = WeekRange::containing(d(day));
            assert_eq!((w.monday, w.sunday), (d("2026-10-12"), d("2026-10-18")), "{day}");
        }
        assert_eq!(WeekRange::containing(d("2026-10-11")).monday, d("2026-10-05"), "Sunday ends the week");
    }

    #[test]
    fn navigation_crosses_months_and_years() {
        let w = WeekRange::containing(d("2026-12-30"));
        assert_eq!(w.monday, d("2026-12-28"));
        assert_eq!(w.sunday, d("2027-01-03"));
        assert_eq!(w.next().monday, d("2027-01-04"));
        assert_eq!(w.prev().monday, d("2026-12-21"));
        assert_eq!(w.next().prev(), w);
        assert_eq!(w.iso_week(), "2026-W53");
    }

    #[test]
    fn days_contains_and_clamp() {
        let w = WeekRange::containing(d("2026-10-07"));
        let days = w.days();
        assert_eq!(days.len(), 7);
        assert_eq!((days[0], days[6]), (w.monday, w.sunday));
        assert!(w.contains(d("2026-10-11")) && !w.contains(d("2026-10-12")));
        assert_eq!(w.clamp(d("2026-10-01")), w.monday);
        assert_eq!(w.clamp(d("2026-10-30")), w.sunday);
        assert_eq!(w.clamp(d("2026-10-08")), d("2026-10-08"));
    }

    #[test]
    fn utc_bounds_span_seven_local_days() {
        let w = WeekRange::containing(d("2026-10-07"));
        let (from, to) = w.utc_bounds();
        assert!(from < to);
        assert_eq!(from, crate::core::time::local_midnight_utc(d("2026-10-05")));
        assert_eq!(to, crate::core::time::local_midnight_utc(d("2026-10-12")));
    }
}
