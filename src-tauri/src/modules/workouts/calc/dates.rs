//! YYYY-MM-DD helpers (progress `lib/date.ts`). Invalid keys are treated as
//! the epoch so pure functions never panic; commands validate at the boundary.

use chrono::{Datelike, Duration, NaiveDate};

use crate::core::day;

fn parse(key: &str) -> NaiveDate {
    day::parse(key).unwrap_or_else(|| NaiveDate::from_ymd_opt(2000, 1, 1).expect("valid epoch"))
}

pub fn key(d: NaiveDate) -> String {
    day::fmt(d)
}

pub fn add_days(k: &str, n: i64) -> String {
    key(parse(k) + Duration::days(n))
}

/// 0 = Sunday … 6 = Saturday (JS `getDay`).
pub fn dow(k: &str) -> u32 {
    parse(k).weekday().num_days_from_sunday()
}

/// Whole days b − a.
pub fn days_between(a: &str, b: &str) -> i64 {
    (parse(b) - parse(a)).num_days()
}

/// Monday on or before `k` — the start of its training week.
pub fn week_start(k: &str) -> String {
    key(day::monday_of(parse(k)))
}

/// Inclusive list of day keys from `from` to `to` (capped like progress's guard).
pub fn range(from: &str, to: &str, cap: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut d = from.to_string();
    while d.as_str() <= to && out.len() < cap {
        out.push(d.clone());
        d = add_days(&d, 1);
    }
    out
}

pub fn is_valid(k: &str) -> bool {
    day::parse(k).is_some()
}

const DOW: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] =
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// "Thu 18 Jun"
pub fn pretty(k: &str) -> String {
    let d = parse(k);
    format!("{} {} {}", DOW[dow(k) as usize], d.day(), MONTHS[d.month0() as usize])
}
