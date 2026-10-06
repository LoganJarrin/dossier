//! Boundary guards (port of `convex/lib/guards.ts`). Every error is a sentence
//! the UI can show as-is.

use chrono::NaiveDate;

use crate::core::day;
use crate::core::error::{AppError, AppResult};

/// `YYYY-MM-DD` that actually exists (rejects 2026-02-30).
pub fn day(value: &str, field: &str) -> AppResult<NaiveDate> {
    day::parse(value)
        .ok_or_else(|| AppError::invalid(format!("{field} must be a real YYYY-MM-DD date, got \"{value}\"")))
}

/// Empty string is allowed (clears the value); otherwise a real date.
pub fn optional_day(value: &str, field: &str) -> AppResult<String> {
    if value.is_empty() {
        return Ok(String::new());
    }
    day(value, field).map(day::fmt)
}

/// `YYYY-Www`, a week that exists in that ISO year.
pub fn week_key(value: &str, field: &str) -> AppResult<String> {
    match day::monday_of_week_key(value) {
        Some(_) => Ok(value.to_string()),
        None => Err(AppError::invalid(format!("{field} must be an ISO week like 2026-W41, got \"{value}\""))),
    }
}

/// `HH:MM` 24-hour, or empty for all day.
pub fn time_hm(value: &str, field: &str) -> AppResult<String> {
    if value.is_empty() {
        return Ok(String::new());
    }
    let b = value.as_bytes();
    let ok = b.len() == 5
        && b[2] == b':'
        && value[..2].parse::<u32>().is_ok_and(|h| h < 24)
        && value[3..].parse::<u32>().is_ok_and(|m| m < 60)
        && b.iter().enumerate().all(|(i, c)| i == 2 || c.is_ascii_digit());
    if ok {
        Ok(value.to_string())
    } else {
        Err(AppError::invalid(format!("{field} must be HH:MM, got \"{value}\"")))
    }
}

/// Whole number clamped into `[min, max]`. Non-finite input collapses to `min`.
pub fn clamp_int(value: f64, min: i64, max: i64) -> i64 {
    if !value.is_finite() {
        return min;
    }
    let rounded = value.round();
    if rounded <= min as f64 {
        min
    } else if rounded >= max as f64 {
        max
    } else {
        rounded as i64
    }
}

/// Trimmed and capped at `max` characters (not bytes). Empty is allowed.
pub fn clean_text(value: &str, max: usize) -> String {
    value.trim().chars().take(max).collect::<String>().trim_end().to_string()
}

pub fn require_text(value: &str, field: &str, max: usize) -> AppResult<String> {
    let cleaned = clean_text(value, max);
    if cleaned.is_empty() {
        return Err(AppError::invalid(format!("{field} cannot be empty")));
    }
    Ok(cleaned)
}

pub fn one_of(value: &str, allowed: &[&str], field: &str) -> AppResult<String> {
    if allowed.contains(&value) {
        Ok(value.to_string())
    } else {
        Err(AppError::invalid(format!("{field} must be one of {}, got \"{value}\"", allowed.join(", "))))
    }
}

/// A section score is blank (None) or a real scaled score in `[min, max]`.
pub fn section_score(value: Option<f64>, field: &str, min: i64, max: i64) -> AppResult<Option<i64>> {
    let Some(v) = value.filter(|v| v.is_finite()) else { return Ok(None) };
    let rounded = v.round() as i64;
    if rounded < min || rounded > max {
        return Err(AppError::invalid(format!("{field} must be between {min} and {max}, got {v}")));
    }
    Ok(Some(rounded))
}

/// `parseFloat` semantics: the leading number of a score like "3.5/4" or "85%".
pub fn parse_score(text: &str) -> Option<f64> {
    let t = text.trim_start();
    let mut end = 0;
    let mut seen_digit = false;
    let mut seen_dot = false;
    for (i, c) in t.char_indices() {
        let ok = match c {
            '+' | '-' => i == 0,
            '.' if !seen_dot => {
                seen_dot = true;
                true
            }
            '0'..='9' => {
                seen_digit = true;
                true
            }
            _ => false,
        };
        if !ok {
            break;
        }
        end = i + c.len_utf8();
    }
    if !seen_digit {
        return None;
    }
    t[..end].trim_end_matches('.').parse::<f64>().ok().filter(|v| v.is_finite())
}

/// http(s) only, so a resource link can never open something local.
pub fn url(value: &str) -> AppResult<String> {
    let v = clean_text(value, 500);
    if v.starts_with("https://") || v.starts_with("http://") {
        Ok(v)
    } else {
        Err(AppError::invalid("links must start with https:// or http://"))
    }
}

/// A review week whose four fields are all blank is deleted, not stored empty.
pub fn is_blank_review(fields: &[&str]) -> bool {
    fields.iter().all(|f| f.is_empty())
}

/// A physics week that is neither done nor annotated is removed.
pub fn is_blank_sheet(done: bool, topics: &str) -> bool {
    !done && topics.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_weeks() {
        assert!(day("2026-02-30", "date").is_err());
        assert!(day("2026-10-06", "date").is_ok());
        assert_eq!(optional_day("", "d").unwrap(), "");
        assert!(week_key("2026-W41", "week").is_ok());
        assert!(week_key("2026-W54", "week").is_err());
        assert!(week_key("2025-W53", "week").is_err());
        assert!(week_key("2026-41", "week").is_err());
    }

    #[test]
    fn times() {
        assert_eq!(time_hm("", "start").unwrap(), "");
        assert!(time_hm("07:45", "start").is_ok());
        assert!(time_hm("24:00", "start").is_err());
        assert!(time_hm("7:45", "start").is_err());
    }

    #[test]
    fn clamps_and_text() {
        assert_eq!(clamp_int(f64::NAN, 0, 25), 0);
        assert_eq!(clamp_int(30.0, 0, 25), 25);
        assert_eq!(clamp_int(-3.0, 0, 25), 0);
        assert_eq!(clamp_int(21.6, 0, 25), 22);
        assert_eq!(clean_text("  hello  ", 3), "hel");
        assert_eq!(clean_text("ab  cd", 3), "ab");
        assert_eq!(clean_text("ééé", 2), "éé");
        assert!(require_text("   ", "title", 10).is_err());
        assert!(one_of("timing", &super::super::vocab::CAUSES, "cause").is_ok());
        assert!(one_of("lazy", &super::super::vocab::CAUSES, "cause").is_err());
    }

    #[test]
    fn section_scores() {
        assert_eq!(section_score(None, "R&W", 200, 800).unwrap(), None);
        assert_eq!(section_score(Some(f64::NAN), "R&W", 200, 800).unwrap(), None);
        assert_eq!(section_score(Some(650.4), "R&W", 200, 800).unwrap(), Some(650));
        assert!(section_score(Some(199.0), "R&W", 200, 800).is_err());
        assert!(section_score(Some(801.0), "R&W", 200, 800).is_err());
    }

    #[test]
    fn score_parsing_matches_parse_float() {
        assert_eq!(parse_score("3"), Some(3.0));
        assert_eq!(parse_score("3.5/4"), Some(3.5));
        assert_eq!(parse_score(" 85%"), Some(85.0));
        assert_eq!(parse_score("-2"), Some(-2.0));
        assert_eq!(parse_score("4."), Some(4.0));
        assert_eq!(parse_score("A-"), None);
        assert_eq!(parse_score(""), None);
        assert_eq!(parse_score("."), None);
    }

    #[test]
    fn blank_rows_and_urls() {
        assert!(is_blank_review(&["", "", "", ""]));
        assert!(!is_blank_review(&["", "x", "", ""]));
        assert!(is_blank_sheet(false, ""));
        assert!(!is_blank_sheet(true, ""));
        assert!(!is_blank_sheet(false, "inclines"));
        assert!(url("https://x.org").is_ok());
        assert!(url("file:///etc/passwd").is_err());
    }
}
