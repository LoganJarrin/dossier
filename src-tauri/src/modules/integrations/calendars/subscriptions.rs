//! iCal subscriptions (`integrations_ics_calendars`): the rows the Settings
//! list shows and the subscribe flow writes. Their events live with every
//! other calendar's (see `store`), under source 'ics' and [`super::ICS_ACCOUNT`].

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

use crate::core::error::AppResult;
use crate::core::text::truncate_chars;

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct IcsCalendar {
    pub id: String,
    pub name: String,
    /// Host of the secret address (never the address itself).
    pub host: String,
    pub color: Option<String>,
    pub visible: bool,
    pub last_error: Option<String>,
    pub synced_at: Option<String>,
    pub event_count: i64,
}

const COLS: &str = "i.id, i.name, i.host, i.color, i.visible, i.last_error, i.synced_at,
    (SELECT COUNT(*) FROM integrations_events e WHERE e.source = 'ics' AND e.calendar_id = i.id)";

fn from_row(r: &Row) -> rusqlite::Result<IcsCalendar> {
    Ok(IcsCalendar {
        id: r.get(0)?,
        name: r.get(1)?,
        host: r.get(2)?,
        color: r.get(3)?,
        visible: r.get(4)?,
        last_error: r.get(5)?,
        synced_at: r.get(6)?,
        event_count: r.get(7)?,
    })
}

pub fn list(c: &Connection) -> AppResult<Vec<IcsCalendar>> {
    let mut st = c.prepare(&format!("SELECT {COLS} FROM integrations_ics_calendars i ORDER BY i.created_at"))?;
    let rows = st.query_map([], from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn get(c: &Connection, id: &str) -> AppResult<Option<IcsCalendar>> {
    let sql = format!("SELECT {COLS} FROM integrations_ics_calendars i WHERE i.id = ?1");
    Ok(c.query_row(&sql, [id], from_row).optional()?)
}

pub fn insert(c: &Connection, id: &str, name: &str, host: &str, color: &str) -> AppResult<()> {
    c.execute(
        "INSERT INTO integrations_ics_calendars(id, name, host, color) VALUES (?1, ?2, ?3, ?4)",
        params![id, name, host, color],
    )?;
    Ok(())
}

pub fn rename(c: &Connection, id: &str, name: &str) -> AppResult<usize> {
    Ok(c.execute("UPDATE integrations_ics_calendars SET name = ?2 WHERE id = ?1", params![id, name])?)
}

/// Remove a subscription and its events.
pub fn delete(c: &mut Connection, id: &str) -> AppResult<()> {
    let tx = c.transaction()?;
    tx.execute("DELETE FROM integrations_events WHERE source = 'ics' AND calendar_id = ?1", [id])?;
    tx.execute("DELETE FROM integrations_ics_calendars WHERE id = ?1", [id])?;
    tx.commit()?;
    Ok(())
}

/// A fetch worked (its window is recorded by `store::replace_events_diff`):
/// clear its error, saying whether there was one.
pub fn clear_error_changed(c: &Connection, id: &str) -> AppResult<bool> {
    Ok(c.execute("UPDATE integrations_ics_calendars SET last_error = NULL WHERE id = ?1 AND last_error IS NOT NULL", [id])? > 0)
}

/// A fetch failed: keep the old events, note why.
pub fn record_failure(c: &Connection, id: &str, msg: &str) -> AppResult<()> {
    c.execute(
        "UPDATE integrations_ics_calendars SET last_error = ?2 WHERE id = ?1",
        params![id, truncate_chars(msg.trim(), 300)],
    )?;
    Ok(())
}
