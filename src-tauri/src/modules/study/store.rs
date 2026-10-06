//! Shared queries used by several study views.

use chrono::NaiveDate;
use rusqlite::{params, Connection, OptionalExtension, Params, Row};
use serde::Serialize;

use super::calendar::CalEvent;
use crate::core::day;
use crate::core::error::{AppError, AppResult};

pub fn rows<T, P: Params>(c: &Connection, sql: &str, p: P, f: impl FnMut(&Row) -> rusqlite::Result<T>) -> AppResult<Vec<T>> {
    let mut st = c.prepare_cached(sql)?;
    let out = st.query_map(p, f)?.collect::<Result<Vec<_>, _>>()?;
    Ok(out)
}

/// Fail with NotFound when an UPDATE/DELETE touched nothing.
pub fn touched(n: usize, what: &str) -> AppResult<()> {
    if n == 0 {
        Err(AppError::not_found(what.to_string()))
    } else {
        Ok(())
    }
}

/// Imported events in `[from, to]`, ordered by day then start.
pub fn imported_events(c: &Connection, from: &str, to: &str) -> AppResult<Vec<CalEvent>> {
    rows(
        c,
        "SELECT day, start_time, end_time, title, location FROM study_imported_events
         WHERE day BETWEEN ?1 AND ?2 ORDER BY day, start_time, title",
        params![from, to],
        |r| Ok(CalEvent { day: r.get(0)?, start: r.get(1)?, end: r.get(2)?, title: r.get(3)?, location: r.get(4)? }),
    )
}

pub fn events_on(events: &[CalEvent], day: &str) -> Vec<CalEvent> {
    events.iter().filter(|e| e.day == day).cloned().collect()
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportStatus {
    /// "ics" / "calendar-json" for an imported file, "google" for the synced
    /// calendar, "ical-url" for a calendar subscribed by iCal address.
    pub source: String,
    /// The imported file's name, or the Google calendar's name.
    pub file_name: String,
    /// The Google account the calendar belongs to; empty for imports.
    pub account: String,
    /// Day of the import, or of the last successful Google sync.
    pub imported_on: String,
    pub timezone: String,
    pub event_count: i64,
    pub first_day: String,
    /// Last imported day, or the last day the Google sync window covers.
    pub last_day: String,
    /// Today is past the last imported day, so school days read as empty.
    pub stale: bool,
}

pub fn import_status(c: &Connection, today: NaiveDate) -> AppResult<Option<ImportStatus>> {
    let status = c
        .query_row(
            "SELECT source, file_name, imported_on, timezone, event_count, first_day, last_day
             FROM study_import_batches ORDER BY id DESC LIMIT 1",
            [],
            |r| {
                Ok(ImportStatus {
                    source: r.get(0)?,
                    file_name: r.get(1)?,
                    account: String::new(),
                    imported_on: r.get(2)?,
                    timezone: r.get(3)?,
                    event_count: r.get(4)?,
                    first_day: r.get(5)?,
                    last_day: r.get(6)?,
                    stale: false,
                })
            },
        )
        .optional()?;
    Ok(status.map(|s| ImportStatus { stale: !s.last_day.is_empty() && day::fmt(today) > s.last_day, ..s }))
}

pub fn last_imported_day(c: &Connection) -> AppResult<String> {
    Ok(c.query_row("SELECT COALESCE(MAX(day), '') FROM study_imported_events", [], |r| r.get(0))?)
}

/// Replace the imported calendar with a new batch, in one transaction.
pub fn store_batch(
    c: &mut Connection,
    source: &str,
    file_name: &str,
    imported_on: &str,
    timezone: &str,
    events: &[CalEvent],
) -> AppResult<()> {
    let tx = c.transaction()?;
    write_batch(&tx, source, file_name, imported_on, timezone, events)?;
    tx.commit()?;
    Ok(())
}

pub fn write_batch(
    tx: &rusqlite::Transaction,
    source: &str,
    file_name: &str,
    imported_on: &str,
    timezone: &str,
    events: &[CalEvent],
) -> AppResult<()> {
    tx.execute("DELETE FROM study_import_batches", [])?;
    let first = events.iter().map(|e| e.day.as_str()).min().unwrap_or("");
    let last = events.iter().map(|e| e.day.as_str()).max().unwrap_or("");
    tx.execute(
        "INSERT INTO study_import_batches(source, file_name, imported_on, timezone, event_count, first_day, last_day)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![source, file_name, imported_on, timezone, events.len() as i64, first, last],
    )?;
    let batch = tx.last_insert_rowid();
    let mut st = tx.prepare_cached(
        "INSERT INTO study_imported_events(batch_id, day, start_time, end_time, title, location) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for e in events {
        st.execute(params![batch, e.day, e.start, e.end, e.title, e.location])?;
    }
    Ok(())
}

/// Ensure a `study_days` row exists so blocks can reference it.
pub fn ensure_day(c: &Connection, day: &str) -> AppResult<()> {
    c.execute("INSERT OR IGNORE INTO study_days(day) VALUES (?1)", [day])?;
    Ok(())
}

/// Drop a day row that carries nothing (no blocks, no note, not absent).
pub fn prune_day(c: &Connection, day: &str) -> AppResult<()> {
    c.execute(
        "DELETE FROM study_days WHERE day = ?1 AND broke = '' AND absent = 0
         AND NOT EXISTS(SELECT 1 FROM study_day_blocks WHERE day = ?1)",
        [day],
    )?;
    Ok(())
}

/// Validate and normalise an imported calendar row; None when it is unusable.
pub fn clean_event(e: &CalEvent) -> Option<CalEvent> {
    use super::guards::{clean_text, time_hm};
    let day = day::parse(&e.day)?;
    let start = time_hm(&e.start, "start").ok()?;
    let end = if start.is_empty() { String::new() } else { time_hm(&e.end, "end").ok()? };
    Some(CalEvent {
        day: day::fmt(day),
        start,
        end,
        title: Some(clean_text(&e.title, 200)).filter(|t| !t.is_empty())?,
        location: clean_text(&e.location, 120),
    })
}
