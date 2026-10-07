//! Module preferences in `workouts_settings` (JSON values).

use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;

use super::cache::write_guard;
use crate::core::error::AppResult;

pub const AUTOFILL: &str = "autofill";
pub const REST_SECONDS: &str = "rest_seconds";

pub fn get(c: &Connection, key: &str) -> AppResult<Option<Value>> {
    let raw: Option<String> = c
        .query_row("SELECT value FROM workouts_settings WHERE key = ?1", [key], |r| r.get(0))
        .optional()?;
    Ok(raw.and_then(|s| serde_json::from_str(&s).ok()))
}

pub fn get_bool(c: &Connection, key: &str) -> AppResult<Option<bool>> {
    Ok(get(c, key)?.and_then(|v| v.as_bool()))
}

pub fn set(c: &Connection, key: &str, value: &Value) -> AppResult<()> {
    let _g = write_guard();
    c.execute(
        "INSERT INTO workouts_settings(key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        (key, serde_json::to_string(value)?),
    )?;
    Ok(())
}
