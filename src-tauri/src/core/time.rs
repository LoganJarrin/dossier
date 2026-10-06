//! Date conventions: calendar days are local `YYYY-MM-DD` strings; instants
//! are RFC 3339 UTC strings. The frontend passes "today" so the user's local
//! date is authoritative.

use chrono::{DateTime, Local, NaiveDate, SecondsFormat, TimeZone, Utc};

use super::error::{AppError, AppResult};

pub fn now_rfc3339() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Parse and validate a `YYYY-MM-DD` day (rejects impossible dates like 02-30).
pub fn parse_day(s: &str) -> AppResult<NaiveDate> {
    super::day::parse(s).ok_or_else(|| AppError::invalid(format!("'{s}' is not a valid YYYY-MM-DD date")))
}

/// The instant format stored in integrations tables, so text comparison
/// orders correctly: `2026-10-06T14:00:00Z`.
pub fn fmt_utc(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub fn now_utc() -> String {
    fmt_utc(Utc::now())
}

/// Parse any RFC 3339 instant and normalise it to [`fmt_utc`].
pub fn normalise_instant(s: &str) -> Option<String> {
    DateTime::parse_from_rfc3339(s).ok().map(|d| fmt_utc(d.with_timezone(&Utc)))
}

/// Validate an instant passed from the webview.
pub fn parse_instant_arg(s: &str, what: &str) -> AppResult<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .map(|d| d.with_timezone(&Utc))
        .map_err(|_| AppError::invalid(format!("{what} must be an RFC 3339 timestamp")))
}

/// Local midnight of `day` as a UTC instant (used to place all-day events).
pub fn local_midnight_utc(day: NaiveDate) -> String {
    let naive = day.and_hms_opt(0, 0, 0).unwrap_or_default();
    match Local.from_local_datetime(&naive).earliest() {
        Some(dt) => fmt_utc(dt.with_timezone(&Utc)),
        None => fmt_utc(Utc.from_utc_datetime(&naive)),
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_impossible_dates() {
        assert_eq!(parse_day("2026-02-30").unwrap_err().code(), "invalid");
        assert_eq!(parse_day("2026-10-06").unwrap(), NaiveDate::from_ymd_opt(2026, 10, 6).unwrap());
    }

    #[test]
    fn normalises_instants_to_utc() {
        assert_eq!(normalise_instant("2026-10-06T09:00:00-04:00").unwrap(), "2026-10-06T13:00:00Z");
        assert!(normalise_instant("2026-10-06").is_none());
    }
}
