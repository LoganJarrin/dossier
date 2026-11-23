//! Argument checks shared by commands and services. Every error is a
//! sentence the UI can show.

use crate::core::error::{AppError, AppResult};
use crate::core::time::parse_day;

pub(crate) fn day(s: &str) -> AppResult<()> {
    parse_day(s).map(|_| ())
}

pub(crate) fn key(s: &str, what: &str) -> AppResult<()> {
    let ok = !s.is_empty()
        && s.len() <= 80
        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if ok {
        Ok(())
    } else {
        Err(AppError::invalid(format!("{what} must be 1–80 characters of letters, digits, '-', '_' or '.'")))
    }
}

pub(crate) fn text(s: &str, max: usize, what: &str) -> AppResult<()> {
    if s.chars().count() <= max {
        Ok(())
    } else {
        Err(AppError::invalid(format!("{what} is limited to {max} characters")))
    }
}

pub(crate) fn number(x: f64, lo: f64, hi: f64, what: &str) -> AppResult<()> {
    if x.is_finite() && x >= lo && x <= hi {
        Ok(())
    } else {
        Err(AppError::invalid(format!("{what} must be between {lo} and {hi}")))
    }
}
