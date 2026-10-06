//! Boundary validation shared by page and comment commands.

use crate::core::error::{AppError, AppResult};

pub const MAX_CONTENT_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_PLAIN_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_TITLE_CHARS: usize = 500;
pub const MAX_ICON_BYTES: usize = 32;
pub const MAX_COMMENT_BYTES: usize = 64 * 1024;
pub const MAX_QUOTE_CHARS: usize = 2000;
pub const MAX_FILE_CHARS: usize = 1000;

pub fn uuid(id: &str, what: &str) -> AppResult<()> {
    uuid::Uuid::parse_str(id)
        .map(|_| ())
        .map_err(|_| AppError::invalid(format!("{what} id is not a valid id")))
}

pub fn title(t: &str) -> AppResult<()> {
    if t.chars().count() > MAX_TITLE_CHARS {
        return Err(AppError::invalid("Titles can be at most 500 characters."));
    }
    Ok(())
}

pub fn icon(i: &str) -> AppResult<()> {
    if i.len() > MAX_ICON_BYTES || i.contains(['\n', '\r']) {
        return Err(AppError::invalid("The page icon should be a single emoji."));
    }
    Ok(())
}

pub fn content_json(c: &str) -> AppResult<()> {
    if c.len() > MAX_CONTENT_BYTES {
        return Err(AppError::invalid(
            "This page is larger than 5 MB; try removing a few large images.",
        ));
    }
    match serde_json::from_str::<serde_json::Value>(c) {
        Ok(serde_json::Value::Array(_)) => Ok(()),
        _ => Err(AppError::invalid("Page content must be a JSON array of blocks.")),
    }
}

pub fn plain_text(p: &str) -> AppResult<()> {
    if p.len() > MAX_PLAIN_BYTES {
        return Err(AppError::invalid("The page's plain text is larger than 2 MB."));
    }
    Ok(())
}

/// Target kinds look like `agents.run` or `repo`: 1–64 chars of [a-z0-9._-].
pub fn target_kind(k: &str) -> AppResult<()> {
    let ok = !k.is_empty()
        && k.len() <= 64
        && k.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'));
    if ok {
        Ok(())
    } else {
        Err(AppError::invalid("Target kinds are 1–64 characters of a-z, 0-9, '.', '_' or '-'."))
    }
}

pub fn target_id(id: &str) -> AppResult<()> {
    if id.trim().is_empty() || id.len() > 300 {
        return Err(AppError::invalid("Target ids must be 1–300 characters."));
    }
    Ok(())
}

pub fn comment_body(b: &str) -> AppResult<()> {
    if b.trim().is_empty() {
        return Err(AppError::invalid("A comment needs some text."));
    }
    if b.len() > MAX_COMMENT_BYTES {
        return Err(AppError::invalid("Comments can be at most 64 KB."));
    }
    Ok(())
}

pub fn position(p: f64) -> AppResult<()> {
    if !p.is_finite() {
        return Err(AppError::invalid("Position must be a finite number."));
    }
    Ok(())
}
