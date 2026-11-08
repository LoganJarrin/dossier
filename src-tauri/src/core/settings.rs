//! The `settings` table: one JSON value per key. Every module reads and
//! writes its settings through here, so the SQL and the `updated_at` rule
//! live in one place.

use rusqlite::{Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use super::error::AppResult;

/// The stored JSON for `key`, or `None` when the row is missing.
pub fn raw(c: &Connection, key: &str) -> AppResult<Option<Value>> {
    let text: Option<String> =
        c.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?;
    Ok(text.map(|s| serde_json::from_str(&s)).transpose()?)
}

/// `key` decoded as `T`; `None` when it is missing, unreadable or the wrong shape.
pub fn get<T: DeserializeOwned>(c: &Connection, key: &str) -> Option<T> {
    raw(c, key).ok().flatten().and_then(|v| serde_json::from_value(v).ok())
}

/// `key` as raw JSON; `None` when it is missing or unreadable.
pub fn value(c: &Connection, key: &str) -> Option<Value> {
    raw(c, key).ok().flatten()
}

pub fn put<T: Serialize + ?Sized>(c: &Connection, key: &str, value: &T) -> AppResult<()> {
    c.execute(
        "INSERT INTO settings(key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value,
           updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')",
        (key, serde_json::to_string(value)?),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(super::super::MIGRATIONS[0].sql).unwrap();
        c
    }

    #[test]
    fn round_trips_and_tolerates_bad_rows() {
        let c = conn();
        assert_eq!(get::<bool>(&c, "a.b"), None);
        put(&c, "a.b", &true).unwrap();
        assert_eq!(get::<bool>(&c, "a.b"), Some(true));
        put(&c, "a.b", &"text").unwrap();
        assert_eq!(get::<bool>(&c, "a.b"), None);
        assert_eq!(value(&c, "a.b"), Some(Value::from("text")));
        c.execute("UPDATE settings SET value = 'not json' WHERE key = 'a.b'", []).unwrap();
        assert!(raw(&c, "a.b").is_err());
        assert_eq!(value(&c, "a.b"), None);
    }
}
