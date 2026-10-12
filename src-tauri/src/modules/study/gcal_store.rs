//! Database side of putting study blocks on Google Calendar: which blocks the
//! next days hold (from `plan`), the calendar Dossier
//! created per account, the block → event mapping, and the last outcome.

use chrono::NaiveDate;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use super::gcal_map::PlannedBlock;
use super::{plan, settings};
use crate::core::day;
use crate::core::error::AppResult;
use crate::modules::integrations::google::calendar_write::EventBody;
use crate::modules::integrations::google::scopes;

const META_LAST_SYNC: &str = "gcal_last_sync";
const META_LAST_ERROR: &str = "gcal_last_error";
/// Mapping rows for days this far back are dropped.
const KEEP_PAST_DAYS: i64 = 30;

/// Blocks for `days` days from `today`, with done flags, exactly as Today plans them.
pub fn planned_blocks(c: &Connection, today: NaiveDate, days: i64) -> AppResult<Vec<PlannedBlock>> {
    Ok(plan::days(c, today, day::shift(today, days - 1))?
        .into_iter()
        .flat_map(|p| {
            let date = p.date;
            p.blocks.into_iter().map(move |b| PlannedBlock {
                day: date,
                key: b.block.key.to_string(),
                label: b.block.label,
                detail: b.block.detail,
                times: b.block.times,
                done: b.done,
            })
        })
        .collect())
}

pub fn calendar_for(c: &Connection, account: &str) -> AppResult<Option<String>> {
    Ok(c
        .query_row("SELECT calendar_id FROM study_gcal_calendars WHERE account = ?1", [account], |r| r.get(0))
        .optional()?)
}

pub fn save_calendar(c: &Connection, account: &str, calendar_id: &str) -> AppResult<()> {
    c.execute(
        "INSERT INTO study_gcal_calendars(account, calendar_id) VALUES (?1, ?2)
         ON CONFLICT(account) DO UPDATE SET calendar_id = excluded.calendar_id",
        params![account, calendar_id],
    )?;
    Ok(())
}

/// The calendar was deleted in Google: forget it and its mapping.
pub fn forget_calendar(c: &Connection, account: &str) -> AppResult<()> {
    c.execute("DELETE FROM study_gcal_events WHERE account = ?1", [account])?;
    c.execute("DELETE FROM study_gcal_calendars WHERE account = ?1", [account])?;
    Ok(())
}

/// Replace the mapping from `from_day` on with what the calendar now holds.
pub fn record_mapping(
    c: &mut Connection,
    account: &str,
    calendar_id: &str,
    from_day: NaiveDate,
    entries: &[(String, EventBody)],
    now: &str,
) -> AppResult<()> {
    let from = day::fmt(from_day);
    let oldest = day::fmt(day::shift(from_day, -KEEP_PAST_DAYS));
    let tx = c.transaction()?;
    tx.execute("DELETE FROM study_gcal_events WHERE account = ?1 AND (day >= ?2 OR day < ?3)", params![account, from, oldest])?;
    {
        let mut st = tx.prepare_cached(
            "INSERT OR REPLACE INTO study_gcal_events(dossier_id, account, calendar_id, event_id, day, fingerprint, synced_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        for (event_id, e) in entries {
            let day = day::fmt(e.start.date());
            st.execute(params![e.dossier_id, account, calendar_id, event_id, day, e.fingerprint, now])?;
        }
    }
    tx.commit()?;
    Ok(())
}

fn set_meta(c: &Connection, key: &str, value: Option<&str>) -> AppResult<()> {
    match value {
        Some(v) => c.execute(
            "INSERT INTO study_meta(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, v],
        )?,
        None => c.execute("DELETE FROM study_meta WHERE key = ?1", [key])?,
    };
    Ok(())
}

fn meta(c: &Connection, key: &str) -> AppResult<Option<String>> {
    Ok(c.query_row("SELECT value FROM study_meta WHERE key = ?1", [key], |r| r.get(0)).optional()?)
}

/// Note a sync's outcome for Settings. Errors are never swallowed.
pub fn record_outcome(c: &Connection, now: &str, error: Option<&str>) -> AppResult<()> {
    if error.is_none() {
        set_meta(c, META_LAST_SYNC, Some(now))?;
    }
    set_meta(c, META_LAST_ERROR, error)
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GcalStatus {
    /// The account blocks go to; None when the feature is off.
    pub account: Option<String>,
    /// That account granted `calendar.app.created`.
    pub can_write: bool,
    pub calendar_id: Option<String>,
    pub calendar_name: &'static str,
    pub last_sync: Option<String>,
    pub last_error: Option<String>,
    /// Events Dossier currently keeps on the calendar.
    pub event_count: i64,
}

pub fn status(c: &Connection) -> AppResult<GcalStatus> {
    let account = settings::google_blocks_account(c);
    let (can_write, calendar_id, event_count) = match &account {
        Some(a) => (
            scopes::has_scope(c, a, scopes::CALENDAR_APP_CREATED)?,
            calendar_for(c, a)?,
            c.query_row("SELECT COUNT(*) FROM study_gcal_events WHERE account = ?1", [a], |r| r.get(0))?,
        ),
        None => (false, None, 0),
    };
    Ok(GcalStatus {
        account,
        can_write,
        calendar_id,
        calendar_name: super::gcal_map::CALENDAR_NAME,
        last_sync: meta(c, META_LAST_SYNC)?,
        last_error: meta(c, META_LAST_ERROR)?,
        event_count,
    })
}

#[cfg(test)]
mod tests {
    use super::super::gcal_map::to_event;
    use super::super::{store, test_conn};
    use super::*;

    fn d(s: &str) -> NaiveDate {
        day::parse(s).unwrap()
    }

    #[test]
    fn planned_blocks_follow_the_schedule_and_done_flags() {
        let c = test_conn();
        store::ensure_day(&c, "2026-10-13").unwrap();
        c.execute("INSERT INTO study_day_blocks VALUES ('2026-10-13', 'e', 1)", []).unwrap();
        // Monday 2026-10-12 … Sunday 2026-10-18.
        let blocks = planned_blocks(&c, d("2026-10-12"), 7).unwrap();
        let monday: Vec<&str> = blocks.iter().filter(|b| b.day == d("2026-10-12")).map(|b| b.key.as_str()).collect();
        assert!(!monday.contains(&"m"), "Mon/Wed/Fri have no morning block");
        let tuesday: Vec<&PlannedBlock> = blocks.iter().filter(|b| b.day == d("2026-10-13")).collect();
        assert_eq!(tuesday[0].key, "m");
        assert!(tuesday.iter().find(|b| b.key == "e").unwrap().done);
        assert!(!tuesday.iter().find(|b| b.key == "s").unwrap().done);
        assert_eq!(blocks.iter().filter(|b| b.day == d("2026-10-17")).map(|b| b.key.as_str()).collect::<Vec<_>>(), ["build", "gym", "flex"]);
        assert_eq!(blocks.last().unwrap().day, d("2026-10-18"));
    }

    #[test]
    fn mapping_and_status_round_trip() {
        let mut c = test_conn();
        c.execute_batch(
            "INSERT INTO integrations_google_accounts(email, granted_scopes)
               VALUES ('me@gmail.com', 'openid https://www.googleapis.com/auth/calendar.app.created');
             INSERT INTO settings(key, value) VALUES ('study.google_blocks', '{\"account\":\"me@gmail.com\"}');",
        )
        .unwrap();
        save_calendar(&c, "me@gmail.com", "cal@group.calendar.google.com").unwrap();
        let blocks = planned_blocks(&c, d("2026-10-13"), 1).unwrap();
        let entries: Vec<(String, EventBody)> = blocks
            .iter()
            .filter_map(|b| to_event(b, "UTC"))
            .enumerate()
            .map(|(i, e)| (format!("g{i}"), e))
            .collect();
        assert_eq!(entries.len(), 4, "Tuesday: morning, help session, deep block, evening session");
        record_mapping(&mut c, "me@gmail.com", "cal@group.calendar.google.com", d("2026-10-13"), &entries, "now").unwrap();
        record_outcome(&c, "2026-10-13T00:00:00Z", None).unwrap();
        let st = status(&c).unwrap();
        assert_eq!(st.account.as_deref(), Some("me@gmail.com"));
        assert!(st.can_write);
        assert_eq!(st.calendar_id.as_deref(), Some("cal@group.calendar.google.com"));
        assert_eq!((st.event_count, st.last_error.as_deref()), (4, None));

        // A re-sync replaces the window rather than adding to it.
        record_mapping(&mut c, "me@gmail.com", "cal@group.calendar.google.com", d("2026-10-13"), &entries[..1], "now").unwrap();
        record_outcome(&c, "later", Some("Google Calendar is unreachable")).unwrap();
        let st = status(&c).unwrap();
        assert_eq!(st.event_count, 1);
        assert_eq!(st.last_error.as_deref(), Some("Google Calendar is unreachable"));
        assert_eq!(st.last_sync.as_deref(), Some("2026-10-13T00:00:00Z"), "a failure keeps the last good sync time");

        forget_calendar(&c, "me@gmail.com").unwrap();
        assert_eq!(calendar_for(&c, "me@gmail.com").unwrap(), None);
        assert_eq!(status(&c).unwrap().event_count, 0);
    }

    #[test]
    fn status_is_off_by_default() {
        let st = status(&test_conn()).unwrap();
        assert_eq!((st.account, st.can_write, st.event_count), (None, false, 0));
    }
}
