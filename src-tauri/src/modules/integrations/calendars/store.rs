//! SQLite access for calendars and events. Google calendars live in
//! `integrations_calendars`, iCal subscriptions in `integrations_ics_calendars`
//! (see `subscriptions`), Cal.com has no calendar row; callers address any of
//! them as `(account, calendar_id)` and this module picks the table.

use rusqlite::{params, Connection, OptionalExtension, Row};

use super::{CalendarInfo, CalendarMeta, CalendarSync, EventRow, Source, VisibleEvent, CALCOM_COLOR, CALCOM_NAME, ICS_ACCOUNT};
use crate::core::error::AppResult;
use crate::core::search::Pattern;
use crate::core::time::now_utc;

const EVENT_COLS: &str = "e.source, e.account, e.calendar_id, e.event_id, e.title, e.start_at, e.end_at, e.all_day,
    e.start_day, e.end_day, e.location, e.meet_link, e.attendees, e.status, e.html_link, e.event_type, e.updated";

fn event_from_row(r: &Row) -> rusqlite::Result<EventRow> {
    Ok(EventRow {
        source: r.get(0)?,
        account: r.get(1)?,
        calendar_id: r.get(2)?,
        event_id: r.get(3)?,
        title: r.get(4)?,
        start_at: r.get(5)?,
        end_at: r.get(6)?,
        all_day: r.get(7)?,
        start_day: r.get(8)?,
        end_day: r.get(9)?,
        location: r.get(10)?,
        meet_link: r.get(11)?,
        attendees: r.get(12)?,
        status: r.get(13)?,
        html_link: r.get(14)?,
        event_type: r.get(15)?,
        updated: r.get(16)?,
    })
}

/// Columns and joins for events on visible calendars of enabled accounts
/// (plus Cal.com), with each calendar's colour and name. Binds `?3` (Cal.com
/// colour) and `?4` (Cal.com name).
const VISIBLE_COLS: &str = "e.source, e.account, e.calendar_id, e.event_id, e.title, e.start_at, e.end_at, e.all_day,
    e.start_day, e.end_day, e.location, e.meet_link, e.attendees, e.status, e.html_link, e.event_type, e.updated,
    COALESCE(cal.color, a.color, i.color, ?3), COALESCE(cal.name, i.name, ?4)";
const VISIBLE_FROM: &str = "FROM integrations_events e
    LEFT JOIN integrations_calendars cal
      ON e.source = 'google' AND cal.account = e.account AND cal.calendar_id = e.calendar_id
    LEFT JOIN integrations_google_accounts a ON e.source = 'google' AND a.email = e.account
    LEFT JOIN integrations_ics_calendars i ON e.source = 'ics' AND i.id = e.calendar_id";
const VISIBLE_WHERE: &str = "e.status <> 'cancelled'
    AND (e.source = 'calcom'
      OR (e.source = 'google' AND cal.visible = 1 AND a.calendar_enabled = 1)
      OR (e.source = 'ics' AND i.visible = 1))";

fn visible_from_row(r: &Row) -> rusqlite::Result<VisibleEvent> {
    Ok(VisibleEvent { row: event_from_row(r)?, color: r.get(17)?, calendar_name: r.get(18)? })
}

/// Refresh one Google account's calendar list, keeping the owner's
/// visibility and colour choices. Calendars gone from Google take their events.
/// Says whether any calendar was added, renamed or removed.
pub fn upsert_google_changed(c: &mut Connection, account: &str, cals: &[CalendarMeta]) -> AppResult<bool> {
    let tx = c.transaction()?;
    let mut changed = 0;
    for cal in cals {
        changed += tx.execute(
            "INSERT INTO integrations_calendars(account, calendar_id, name, color, is_primary, visible)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(account, calendar_id) DO UPDATE SET name = excluded.name, is_primary = excluded.is_primary
             WHERE name IS NOT excluded.name OR is_primary IS NOT excluded.is_primary",
            params![account, cal.id, cal.name, cal.color, cal.primary, cal.selected],
        )?;
    }
    let keep: Vec<&str> = cals.iter().map(|c| c.id.as_str()).collect();
    let existing: Vec<String> = tx
        .prepare("SELECT calendar_id FROM integrations_calendars WHERE account = ?1")?
        .query_map([account], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for id in existing.iter().filter(|id| !keep.contains(&id.as_str())) {
        changed += tx.execute("DELETE FROM integrations_calendars WHERE account = ?1 AND calendar_id = ?2", params![account, id])?;
        tx.execute(
            "DELETE FROM integrations_events WHERE source = ?1 AND account = ?2 AND calendar_id = ?3",
            params![Source::Google, account, id],
        )?;
    }
    tx.commit()?;
    Ok(changed > 0)
}

/// Register a calendar Dossier just created (e.g. "Dossier · Study") as hidden
/// in Dossier's own views; the next sync keeps that choice. No-op if known.
pub fn add_hidden_calendar(c: &Connection, account: &str, calendar_id: &str, name: &str) -> AppResult<()> {
    c.execute(
        "INSERT INTO integrations_calendars(account, calendar_id, name, visible) VALUES (?1, ?2, ?3, 0)
         ON CONFLICT(account, calendar_id) DO NOTHING",
        params![account, calendar_id, name],
    )?;
    Ok(())
}

/// Every calendar: Google calendars first, then iCal subscriptions.
pub fn list_calendars(c: &Connection) -> AppResult<Vec<CalendarInfo>> {
    let mut st = c.prepare(
        "SELECT account, calendar_id, name, color, is_primary, visible, 0 AS grp FROM integrations_calendars
         UNION ALL
         SELECT ?1, id, name, color, 0, visible, 1 FROM integrations_ics_calendars
         ORDER BY grp, account, is_primary DESC, name",
    )?;
    let rows = st
        .query_map([ICS_ACCOUNT], |r| {
            Ok(CalendarInfo {
                account: r.get(0)?,
                calendar_id: r.get(1)?,
                name: r.get(2)?,
                color: r.get(3)?,
                is_primary: r.get(4)?,
                visible: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Change a calendar's visibility or colour. Returns rows changed (0: unknown).
pub fn update_calendar(c: &Connection, account: &str, id: &str, visible: Option<bool>, color: Option<&str>) -> AppResult<usize> {
    if account == ICS_ACCOUNT {
        return Ok(c.execute(
            "UPDATE integrations_ics_calendars SET visible = COALESCE(?2, visible), color = COALESCE(?3, color)
             WHERE id = ?1",
            params![id, visible, color],
        )?);
    }
    Ok(c.execute(
        "UPDATE integrations_calendars SET visible = COALESCE(?3, visible), color = COALESCE(?4, color)
         WHERE account = ?1 AND calendar_id = ?2",
        params![account, id, visible, color],
    )?)
}

/// Whether a sync's result for this calendar should still be kept: the Google
/// account is connected with calendars on and still lists the calendar, or
/// the iCal subscription still exists. Checked in the same database call as
/// the write, so a removal mid-sync leaves nothing behind.
fn still_wanted(c: &Connection, source: Source, account: &str, calendar_id: &str) -> AppResult<bool> {
    Ok(match source {
        Source::Google => c.query_row(
            "SELECT EXISTS(SELECT 1 FROM integrations_google_accounts a
               JOIN integrations_calendars cal ON cal.account = a.email
             WHERE a.email = ?1 AND a.calendar_enabled = 1 AND cal.calendar_id = ?2)",
            params![account, calendar_id],
            |r| r.get(0),
        )?,
        Source::Ics => {
            account == ICS_ACCOUNT
                && c.query_row(
                    "SELECT EXISTS(SELECT 1 FROM integrations_ics_calendars WHERE id = ?1)",
                    [calendar_id],
                    |r| r.get(0),
                )?
        }
        Source::Calcom => true,
    })
}

fn mark_synced(c: &Connection, source: Source, account: &str, calendar_id: &str, (from, to): (&str, &str)) -> AppResult<()> {
    let at = now_utc();
    match source {
        Source::Google => c.execute(
            "UPDATE integrations_calendars SET synced_at = ?3, synced_from = ?4, synced_to = ?5
             WHERE account = ?1 AND calendar_id = ?2",
            params![account, calendar_id, at, from, to],
        )?,
        Source::Ics => c.execute(
            "UPDATE integrations_ics_calendars SET synced_at = ?2, synced_from = ?3, synced_to = ?4 WHERE id = ?1",
            params![calendar_id, at, from, to],
        )?,
        Source::Calcom => 0,
    };
    Ok(())
}

/// Replace one calendar's events inside `[min, max)` with `rows` and record
/// the window as synced. Returns `None`, writing nothing, when the calendar is
/// no longer wanted (disconnected or unsubscribed while it was fetched), else
/// whether the window now holds different events than before.
pub fn replace_events_diff(
    c: &mut Connection,
    source: Source,
    account: &str,
    calendar_id: &str,
    (min, max): (&str, &str),
    rows: &[EventRow],
) -> AppResult<Option<bool>> {
    let tx = c.transaction()?;
    if !still_wanted(&tx, source, account, calendar_id)? {
        return Ok(None);
    }
    let old = {
        let mut st = tx.prepare(&format!(
            "SELECT {EVENT_COLS} FROM integrations_events e
             WHERE e.source = ?1 AND e.account = ?2 AND e.calendar_id = ?3 AND e.end_at > ?4 AND e.start_at < ?5"
        ))?;
        let old = st.query_map(params![source, account, calendar_id, min, max], event_from_row)?.collect::<Result<Vec<_>, _>>()?;
        old
    };
    let changed = events_differ(old, rows, (min, max));
    tx.execute(
        "DELETE FROM integrations_events WHERE source = ?1 AND account = ?2 AND calendar_id = ?3
           AND end_at > ?4 AND start_at < ?5",
        params![source, account, calendar_id, min, max],
    )?;
    {
        let mut st = tx.prepare(
            "INSERT OR REPLACE INTO integrations_events(source, account, calendar_id, event_id, title, start_at, end_at,
               all_day, start_day, end_day, location, meet_link, attendees, status, html_link, event_type, updated)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)",
        )?;
        for e in rows {
            st.execute(params![
                e.source, e.account, e.calendar_id, e.event_id, e.title, e.start_at, e.end_at, e.all_day,
                e.start_day, e.end_day, e.location, e.meet_link, e.attendees, e.status, e.html_link,
                e.event_type, e.updated
            ])?;
        }
    }
    mark_synced(&tx, source, account, calendar_id, (min, max))?;
    tx.commit()?;
    Ok(Some(changed))
}

/// Whether storing `new` over the window `[min, max)` changes what it held
/// (`old`, one calendar's rows there). A later copy of an event id replaces an
/// earlier one, as the INSERT OR REPLACE does; rows outside the window are
/// left out, since the window query never reads them back.
pub fn events_differ(mut old: Vec<EventRow>, new: &[EventRow], (min, max): (&str, &str)) -> bool {
    let mut latest: std::collections::BTreeMap<&str, &EventRow> = std::collections::BTreeMap::new();
    for e in new.iter().filter(|e| e.end_at.as_str() > min && e.start_at.as_str() < max) {
        latest.insert(e.event_id.as_str(), e);
    }
    old.sort_by(|a, b| a.event_id.cmp(&b.event_id));
    old.len() != latest.len() || old.iter().zip(latest.values()).any(|(a, b)| a != *b)
}

/// Delete every event from `source`, returning how many went.
pub fn clear_source_events(c: &Connection, source: Source) -> AppResult<usize> {
    Ok(c.execute("DELETE FROM integrations_events WHERE source = ?1", [source])?)
}

/// Forget a Google account's calendars and events.
pub fn remove_google_account(c: &Connection, email: &str) -> AppResult<()> {
    c.execute("DELETE FROM integrations_calendars WHERE account = ?1", [email])?;
    c.execute("DELETE FROM integrations_events WHERE source = ?1 AND account = ?2", params![Source::Google, email])?;
    Ok(())
}

/// Events overlapping `[from, to)` (UTC instants) on visible calendars of
/// enabled accounts, plus Cal.com, cancelled ones left out, each with its
/// calendar's colour and name. What every view of "my calendar" reads.
pub fn visible_events(c: &Connection, from: &str, to: &str) -> AppResult<Vec<VisibleEvent>> {
    let mut st = c.prepare(&format!(
        "SELECT {VISIBLE_COLS} {VISIBLE_FROM}
         WHERE e.end_at > ?1 AND e.start_at < ?2 AND {VISIBLE_WHERE}
         ORDER BY e.start_at, e.title"
    ))?;
    let rows = st.query_map(params![from, to, CALCOM_COLOR, CALCOM_NAME], visible_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Visible events starting in `[from, to)` whose title or location matches
/// `p` (`?5` exact, `?6` prefix, `?7` contains), best title match first,
/// then nearest to `near`; at most `cap`.
pub fn search_events(c: &Connection, p: &Pattern, (from, to): (&str, &str), near: &str, cap: i64) -> AppResult<Vec<VisibleEvent>> {
    let rank = "CASE WHEN lower(e.title) = lower(?5) THEN 0 WHEN e.title LIKE ?6 ESCAPE '\\' THEN 1 \
         WHEN e.title LIKE ?7 ESCAPE '\\' THEN 2 ELSE 3 END";
    let mut st = c.prepare_cached(&format!(
        "SELECT {VISIBLE_COLS} {VISIBLE_FROM}
         WHERE e.start_at >= ?1 AND e.start_at < ?2 AND {VISIBLE_WHERE}
           AND (e.title LIKE ?7 ESCAPE '\\' OR COALESCE(e.location, '') LIKE ?7 ESCAPE '\\')
         ORDER BY {rank}, abs(julianday(e.start_at) - julianday(?8)) LIMIT ?9"
    ))?;
    let rows = st
        .query_map(params![from, to, CALCOM_COLOR, CALCOM_NAME, p.exact, p.prefix, p.contains, near, cap], visible_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Whether any calendar source is set up: a Google account with calendars
/// on, an iCal subscription, or Cal.com bookings synced (Cal.com has no row
/// of its own, and its key lives in the keychain, which this cannot read).
pub fn connected(c: &Connection) -> AppResult<bool> {
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM integrations_google_accounts WHERE calendar_enabled = 1)
             OR EXISTS(SELECT 1 FROM integrations_ics_calendars)
             OR EXISTS(SELECT 1 FROM integrations_events WHERE source = ?1)",
        [Source::Calcom],
        |r| r.get(0),
    )?)
}

/// One Google calendar's or iCal subscription's name and sync window.
pub fn calendar_sync(c: &Connection, account: &str, calendar_id: &str) -> AppResult<Option<CalendarSync>> {
    fn map(r: &Row<'_>) -> rusqlite::Result<CalendarSync> {
        Ok(CalendarSync { name: r.get(0)?, synced_at: r.get(1)?, synced_from: r.get(2)?, synced_to: r.get(3)? })
    }
    let found = if account == ICS_ACCOUNT {
        c.query_row(
            "SELECT name, synced_at, synced_from, synced_to FROM integrations_ics_calendars WHERE id = ?1",
            [calendar_id],
            map,
        )
    } else {
        c.query_row(
            "SELECT name, synced_at, synced_from, synced_to FROM integrations_calendars
             WHERE account = ?1 AND calendar_id = ?2",
            params![account, calendar_id],
            map,
        )
    };
    Ok(found.optional()?)
}

/// One Google calendar's (or iCal subscription's) events, regardless of its
/// visibility. Timed events overlapping the UTC range `[from_utc, to_utc)`;
/// all-day events whose local days `[start_day, end_day)` touch `[from_day, to_day]`.
pub fn calendar_events(
    c: &Connection,
    account: &str,
    calendar_id: &str,
    (from_utc, to_utc): (&str, &str),
    (from_day, to_day): (&str, &str),
) -> AppResult<Vec<EventRow>> {
    let mut st = c.prepare_cached(&format!(
        "SELECT {EVENT_COLS}
         FROM integrations_events e
         WHERE e.source IN ('google', 'ics') AND e.account = ?1 AND e.calendar_id = ?2
           AND ((e.all_day = 0 AND e.end_at > ?3 AND e.start_at < ?4)
             OR (e.all_day = 1 AND e.end_day > ?5 AND e.start_day <= ?6))
         ORDER BY e.start_at, e.title"
    ))?;
    let rows = st
        .query_map(params![account, calendar_id, from_utc, to_utc, from_day, to_day], event_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
