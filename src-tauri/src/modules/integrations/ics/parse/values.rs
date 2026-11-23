//! DATE / DATE-TIME / DURATION values (RFC 5545 §3.3) and their conversions
//! to and from the `rrule` crate's zoned times.

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;

use super::lines::Prop;
use super::zones::Zones;

/// A point in a feed: a whole day, a UTC instant, or a wall time in a zone
/// (TZID times and floating times, resolved to a zone when parsed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stamp {
    Date(NaiveDate),
    Utc(NaiveDateTime),
    Zoned(NaiveDateTime, Tz),
}

/// Wall time in `tz` as an instant; a time inside a DST gap moves on an hour.
pub fn local_to_utc(local: NaiveDateTime, tz: Tz) -> DateTime<Utc> {
    tz.from_local_datetime(&local)
        .earliest()
        .or_else(|| tz.from_local_datetime(&(local + Duration::hours(1))).earliest())
        .map(|t| t.with_timezone(&Utc))
        .unwrap_or_else(|| Utc.from_utc_datetime(&local))
}

/// Local midnight of `day` in `tz`.
pub fn midnight(day: NaiveDate, tz: Tz) -> DateTime<Utc> {
    local_to_utc(day.and_time(NaiveTime::MIN), tz)
}

impl Stamp {
    pub fn is_date(&self) -> bool {
        matches!(self, Stamp::Date(_))
    }

    /// The instant it names. A whole day is local midnight in `tz`.
    pub fn instant(&self, tz: Tz) -> DateTime<Utc> {
        match *self {
            Stamp::Date(d) => midnight(d, tz),
            Stamp::Utc(t) => Utc.from_utc_datetime(&t),
            Stamp::Zoned(t, z) => local_to_utc(t, z),
        }
    }

    /// The calendar day in its own zone (what a DATE-form EXDATE matches).
    pub fn own_date(&self) -> NaiveDate {
        match *self {
            Stamp::Date(d) => d,
            Stamp::Utc(t) | Stamp::Zoned(t, _) => t.date(),
        }
    }

    /// A stable instance key: `YYYYMMDD` for days, the UTC instant otherwise.
    /// RECURRENCE-ID and EXDATE values are matched against occurrences by it.
    pub fn key(&self) -> String {
        match self {
            Stamp::Date(d) => d.format("%Y%m%d").to_string(),
            _ => self.instant(chrono_tz::UTC).format("%Y%m%dT%H%M%SZ").to_string(),
        }
    }

    /// As an `rrule` start time. Days expand at UTC midnight so DST never
    /// shifts them onto another date.
    pub fn to_rrule(&self) -> DateTime<rrule::Tz> {
        match *self {
            Stamp::Date(d) => Utc.from_utc_datetime(&d.and_time(NaiveTime::MIN)).with_timezone(&rrule::Tz::UTC),
            Stamp::Utc(t) => Utc.from_utc_datetime(&t).with_timezone(&rrule::Tz::UTC),
            Stamp::Zoned(t, z) => local_to_utc(t, z).with_timezone(&rrule::Tz::Tz(z)),
        }
    }

    /// An `rrule` occurrence back in the shape of this (the series start).
    pub fn like(&self, dt: &DateTime<rrule::Tz>) -> Stamp {
        let utc = dt.with_timezone(&Utc);
        match *self {
            Stamp::Date(_) => Stamp::Date(utc.date_naive()),
            Stamp::Utc(_) => Stamp::Utc(utc.naive_utc()),
            Stamp::Zoned(_, z) => Stamp::Zoned(utc.with_timezone(&z).naive_local(), z),
        }
    }
}

fn parse_datetime(v: &str) -> Option<NaiveDateTime> {
    let v = v.trim().trim_end_matches(['Z', 'z']);
    NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M%S")
        .or_else(|_| NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M"))
        .ok()
}

/// One value with its property's parameters.
pub fn parse_value(value: &str, prop: &Prop, zones: &Zones) -> Option<Stamp> {
    let value = value.trim();
    // RDATE;VALUE=PERIOD:start/end — only the start matters here.
    let value = value.split('/').next().unwrap_or(value);
    let date_param = prop.param("VALUE").is_some_and(|v| v.eq_ignore_ascii_case("DATE"));
    if date_param || (value.len() == 8 && !value.contains('T')) {
        return NaiveDate::parse_from_str(value.get(..8)?, "%Y%m%d").ok().map(Stamp::Date);
    }
    let naive = parse_datetime(value)?;
    if value.ends_with(['Z', 'z']) {
        return Some(Stamp::Utc(naive));
    }
    let tz = prop.param("TZID").map(|id| zones.resolve(id)).unwrap_or_else(|| zones.floating());
    Some(Stamp::Zoned(naive, tz))
}

/// A single-valued property such as DTSTART or RECURRENCE-ID.
pub fn parse_prop(prop: &Prop, zones: &Zones) -> Option<Stamp> {
    parse_value(&prop.value, prop, zones)
}

/// A comma list such as `EXDATE;TZID=…:20261005T090000,20261012T090000`.
pub fn parse_list(prop: &Prop, zones: &Zones) -> Vec<Stamp> {
    prop.value.split(',').filter(|v| !v.trim().is_empty()).filter_map(|v| parse_value(v, prop, zones)).collect()
}

/// `[+-]P[nW][nD][T[nH][nM][nS]]`. Negative durations count as zero.
pub fn parse_duration(s: &str) -> Option<Duration> {
    let s = s.trim();
    let (negative, s) = match s.as_bytes().first()? {
        b'-' => (true, &s[1..]),
        b'+' => (false, &s[1..]),
        _ => (false, s),
    };
    let body = s.strip_prefix(['P', 'p'])?;
    let mut total = 0i64;
    let mut num = String::new();
    let mut seen_unit = false;
    for c in body.chars() {
        match c.to_ascii_uppercase() {
            '0'..='9' => num.push(c),
            'T' => {}
            unit @ ('W' | 'D' | 'H' | 'M' | 'S') => {
                let n: i64 = num.parse().ok()?;
                num.clear();
                seen_unit = true;
                let secs = match unit {
                    'W' => 7 * 86_400,
                    'D' => 86_400,
                    'H' => 3_600,
                    'M' => 60,
                    _ => 1,
                };
                total = total.checked_add(n.checked_mul(secs)?)?;
            }
            _ => return None,
        }
    }
    if !seen_unit || !num.is_empty() {
        return None;
    }
    // Ten years is far beyond any real event and keeps chrono in range.
    Some(if negative { Duration::zero() } else { Duration::seconds(total.min(10 * 366 * 86_400)) })
}
