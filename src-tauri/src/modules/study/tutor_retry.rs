//! Retry detection for tutor sessions: "retry 16 Oct: …", "retry Oct 16 …",
//! "… retry still 15 Oct", "retry tomorrow", "retry in 3 days", "retry Thu".
//! Dates without a year resolve to their next occurrence on or after the
//! session day; relative words resolve against the session day.

use std::sync::LazyLock;

use chrono::{Datelike, Months, NaiveDate, Weekday};
use regex::Regex;
use serde::Serialize;

use super::vocab;
use crate::core::day;

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Retry {
    /// `YYYY-MM-DD`.
    pub day: String,
    pub subject: String,
    pub text: String,
}

const MONTHS: &str = r"jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|june?|july?|aug(?:ust)?|sep(?:t(?:ember)?)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?";

static RETRY_WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:re-?try|retries|re-?do|re-?test)\b").expect("retry regex"));
static DAY_MONTH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"(?i)\b(\d{{1,2}})(?:st|nd|rd|th)?\s+(?:of\s+)?({MONTHS})\.?(?:,?\s+(\d{{4}}))?\b"))
        .expect("day-month regex")
});
static MONTH_DAY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"(?i)\b({MONTHS})\.?\s+(\d{{1,2}})(?:st|nd|rd|th)?\b(?:,?\s+(\d{{4}})\b)?"))
        .expect("month-day regex")
});
static ISO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(\d{4}-\d{2}-\d{2})\b").expect("iso regex"));
static RELATIVE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:(?P<dat>(?:the\s+)?day\s+after\s+tomorrow)|(?P<tom>tomorrow)|(?P<tod>today|tonight)|(?P<nw>next\s+week)|in\s+(?P<n>\d{1,2}|a|an|one|two|three|four|five|six|seven)\s+(?P<unit>days?|weeks?))\b",
    )
    .expect("relative regex")
});
static WEEKDAY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:on\s+|next\s+|this\s+)?(monday|mon|tuesday|tues|tue|wednesday|wed|thursday|thurs|thur|thu|friday|fri|saturday|sunday)\b")
        .expect("weekday regex")
});

/// Words left dangling once the retry word and the date are cut out.
const FILLERS: &[&str] = &["still", "on", "by", "for", "due", "again", "is", "at", "then", "and", "scheduled", "set", "planned"];

/// Split into clauses on `;`, newlines and sentence ends (". " before a capital),
/// never inside parentheses or brackets.
pub fn clauses(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    for (i, &c) in chars.iter().enumerate() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            _ => {}
        }
        let sentence_end = matches!(c, '.' | '!' | '?')
            && depth == 0
            && chars.get(i + 1).is_some_and(|n| n.is_whitespace())
            && chars[i + 1..].iter().find(|n| !n.is_whitespace()).is_some_and(|n| n.is_uppercase());
        if (depth == 0 && c == ';') || c == '\n' || sentence_end {
            if sentence_end {
                cur.push(c);
            }
            out.push(std::mem::take(&mut cur));
            continue;
        }
        cur.push(c);
    }
    out.push(cur);
    out.into_iter()
        .map(|s| s.trim().trim_end_matches(['.', '!', '?']).trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn month_number(name: &str) -> Option<u32> {
    let m = name.get(..3)?.to_lowercase();
    ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"]
        .iter()
        .position(|x| *x == m)
        .map(|i| i as u32 + 1)
}

fn small_number(word: &str) -> Option<i64> {
    match word.to_lowercase().as_str() {
        "a" | "an" | "one" => Some(1),
        "two" => Some(2),
        "three" => Some(3),
        "four" => Some(4),
        "five" => Some(5),
        "six" => Some(6),
        "seven" => Some(7),
        w => w.parse().ok(),
    }
}

fn weekday(word: &str) -> Option<Weekday> {
    let w = word.to_lowercase();
    Some(match w.get(..3)? {
        "mon" => Weekday::Mon,
        "tue" => Weekday::Tue,
        "wed" => Weekday::Wed,
        "thu" => Weekday::Thu,
        "fri" => Weekday::Fri,
        "sat" => Weekday::Sat,
        "sun" => Weekday::Sun,
        _ => return None,
    })
}

/// A found date: the day, the byte span it covers, and a note when it needs checking.
struct Found {
    day: NaiveDate,
    start: usize,
    end: usize,
    note: Option<String>,
}

/// Month and day with an optional year; without a year, the next occurrence.
fn absolute(session: NaiveDate, month: u32, day: u32, year: Option<i32>, phrase: &str) -> Result<(NaiveDate, Option<String>), String> {
    let bad = || format!("“{phrase}” is not a real date, so that retry was skipped.");
    if let Some(y) = year {
        let d = NaiveDate::from_ymd_opt(y, month, day).ok_or_else(bad)?;
        let note = (d < session).then(|| format!("The retry on {} is before this session's day.", day::fmt(d)));
        return Ok((d, note));
    }
    let this_year = NaiveDate::from_ymd_opt(session.year(), month, day);
    match this_year {
        Some(d) if d >= session => Ok((d, None)),
        Some(d) => {
            let next = d.checked_add_months(Months::new(12)).ok_or_else(bad)?;
            let note = (day::days_between(d, session) <= 14).then(|| {
                format!("“{phrase}” is before this session's day, so it was read as {}; check the date.", day::fmt(next))
            });
            Ok((next, note))
        }
        // 29 Feb in a non-leap year: try the following years.
        None => (1..=4)
            .find_map(|k| NaiveDate::from_ymd_opt(session.year() + k, month, day))
            .map(|d| (d, None))
            .ok_or_else(bad),
    }
}

/// The date a retry clause names. A calendar date ("16 Oct", "Oct 16",
/// "2026-10-16") wins over a relative one ("tomorrow", "Thu"); within a kind,
/// the first in the clause wins.
fn first_date(clause: &str, session: NaiveDate) -> Option<Result<Found, String>> {
    let mut best: Option<Result<Found, String>> = None;
    let mut best_rank = (2u8, usize::MAX);
    let mut consider = |calendar: bool, start: usize, r: Result<(NaiveDate, Option<String>, usize), String>| {
        let rank = (u8::from(!calendar), start);
        if rank < best_rank {
            best_rank = rank;
            best = Some(r.map(|(day, note, end)| Found { day, start, end, note }));
        }
    };
    if let Some(c) = DAY_MONTH.captures(clause) {
        let m = c.get(0).map_or(0..0, |m| m.range());
        let parsed = (|| {
            let day: u32 = c.get(1)?.as_str().parse().ok()?;
            let month = month_number(c.get(2)?.as_str())?;
            Some((month, day, c.get(3).and_then(|y| y.as_str().parse::<i32>().ok())))
        })();
        if let Some((mo, d, y)) = parsed {
            consider(true, m.start, absolute(session, mo, d, y, &clause[m.clone()]).map(|(a, b)| (a, b, m.end)));
        }
    }
    if let Some(c) = MONTH_DAY.captures(clause) {
        let m = c.get(0).map_or(0..0, |m| m.range());
        let parsed = (|| {
            let month = month_number(c.get(1)?.as_str())?;
            let day: u32 = c.get(2)?.as_str().parse().ok()?;
            Some((month, day, c.get(3).and_then(|y| y.as_str().parse::<i32>().ok())))
        })();
        if let Some((mo, d, y)) = parsed {
            consider(true, m.start, absolute(session, mo, d, y, &clause[m.clone()]).map(|(a, b)| (a, b, m.end)));
        }
    }
    if let Some(m) = ISO.find(clause) {
        let r = day::parse(m.as_str())
            .map(|d| (d, (d < session).then(|| format!("The retry on {} is before this session's day.", m.as_str())), m.end()))
            .ok_or_else(|| format!("“{}” is not a real date, so that retry was skipped.", m.as_str()));
        consider(true, m.start(), r);
    }
    if let Some(c) = RELATIVE.captures(clause) {
        let m = c.get(0).map_or(0..0, |m| m.range());
        let offset = if c.name("dat").is_some() {
            Some(2)
        } else if c.name("tom").is_some() {
            Some(1)
        } else if c.name("tod").is_some() {
            Some(0)
        } else if c.name("nw").is_some() {
            Some(7)
        } else {
            let n = c.name("n").and_then(|n| small_number(n.as_str()));
            let weeks = c.name("unit").is_some_and(|u| u.as_str().to_lowercase().starts_with("week"));
            n.map(|n| if weeks { n * 7 } else { n })
        };
        if let Some(o) = offset {
            consider(false, m.start, Ok((day::shift(session, o), None, m.end)));
        }
    }
    if let Some(c) = WEEKDAY.captures(clause) {
        let m = c.get(0).map_or(0..0, |m| m.range());
        if let Some(wd) = c.get(1).and_then(|w| weekday(w.as_str())) {
            let ahead = (7 + wd.num_days_from_monday() as i64 - session.weekday().num_days_from_monday() as i64) % 7;
            let ahead = if ahead == 0 { 7 } else { ahead };
            consider(false, m.start, Ok((day::shift(session, ahead), None, m.end)));
        }
    }
    best
}

/// Cut byte ranges out of `text`, then trim punctuation and dangling filler words.
fn strip(text: &str, mut cuts: Vec<std::ops::Range<usize>>) -> String {
    cuts.sort_by_key(|r| r.start);
    let mut merged: Vec<std::ops::Range<usize>> = Vec::new();
    for r in cuts {
        let n = merged.len();
        if n > 0 && r.start <= merged[n - 1].end {
            merged[n - 1].end = merged[n - 1].end.max(r.end);
        } else {
            merged.push(r);
        }
    }
    let mut s = text.to_string();
    for r in merged.into_iter().rev() {
        if r.end <= s.len() && s.is_char_boundary(r.start) && s.is_char_boundary(r.end) {
            s.replace_range(r, " ");
        }
    }
    let punct: &[char] = &[':', ',', '-', '–', '—', '.', ';', ' ', '\t'];
    let dangling = |w: &str| {
        let bare = w.trim_matches(punct).to_lowercase();
        bare.is_empty() || FILLERS.contains(&bare.as_str())
    };
    let words: Vec<&str> = s.split_whitespace().collect();
    let first = words.iter().position(|w| !dangling(*w)).unwrap_or(words.len());
    let last = words.iter().rposition(|w| !dangling(*w)).map_or(first, |i| i + 1);
    let words = &words[first..last.max(first)];
    words.join(" ").trim_matches(punct).trim().to_string()
}

/// Retries in one section's text. `label_subject` is the section's own subject
/// (PHYSICS → Physics); `fallback` is the session's guessed subject.
pub fn find(text: &str, session: NaiveDate, label_subject: Option<&str>, fallback: &str) -> (Vec<Retry>, Vec<String>) {
    let mut retries = Vec::new();
    let mut warnings = Vec::new();
    let parts = clauses(text);
    for (i, clause) in parts.iter().enumerate() {
        let Some(word) = RETRY_WORD.find(clause) else { continue };
        let found = match first_date(clause, session) {
            None => {
                warnings.push(format!("“{clause}” mentions a retry without a day, so it stays in the journal only."));
                continue;
            }
            Some(Err(w)) => {
                warnings.push(w);
                continue;
            }
            Some(Ok(f)) => f,
        };
        warnings.extend(found.note);
        // "Thu 16 Oct": the weekday goes too.
        let weekday_cut = WEEKDAY.find(clause).map(|m| m.range()).into_iter();
        let mut body = strip(clause, [word.range(), found.start..found.end].into_iter().chain(weekday_cut).collect());
        if body.is_empty() && i > 0 {
            body = strip(&parts[i - 1], Vec::new());
        }
        let subject = vocab::guess_subject(clause)
            .or_else(|| vocab::guess_subject(text))
            .or(label_subject)
            .unwrap_or(fallback)
            .to_string();
        retries.push(Retry { day: day::fmt(found.day), subject, text: body.chars().take(280).collect() });
    }
    (retries, warnings)
}

#[cfg(test)]
#[path = "tutor_retry_tests.rs"]
mod tests;
