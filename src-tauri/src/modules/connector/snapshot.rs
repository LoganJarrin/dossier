//! Build, size-cap and hash the snapshot. Everything except reading the
//! database is pure so the shape, scope and cap are unit-tested.

use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use chrono_tz::Tz;
use rusqlite::Connection;
use serde_json::json;

use super::model::{Sections, Snapshot, SCHEMA_VERSION};
use super::{calendar, study};
use crate::core::error::{AppError, AppResult};
use crate::modules::study::export::timezone as effective_timezone;

/// Largest body ever POSTed.
pub const MAX_BYTES: usize = 1_000_000;
/// The schedule is never cut below this many days to make room.
const MIN_SCHEDULE_DAYS: usize = 7;

/// The section names a snapshot carries, in order. Tests pin this list so a
/// new section is always a deliberate scope change.
#[cfg(test)]
pub const SECTION_NAMES: [&str; 7] = [
    "study_today",
    "study_courses",
    "study_assignments",
    "study_schedule",
    "study_stats",
    "calendar_list",
    "calendar_events",
];

pub fn local_today(now: DateTime<Utc>, tz: Tz) -> NaiveDate {
    now.with_timezone(&tz).date_naive()
}

pub fn build(c: &Connection, now: DateTime<Utc>) -> AppResult<Snapshot> {
    let tz = effective_timezone(c);
    build_in(c, now, tz)
}

pub fn build_in(c: &Connection, now: DateTime<Utc>, tz: Tz) -> AppResult<Snapshot> {
    let today = local_today(now, tz);
    let s = study::build(c, today)?;
    let (calendar_list, calendar_events) = calendar::build(c, today, tz)?;
    Ok(Snapshot {
        schema: SCHEMA_VERSION,
        generated_at: now.to_rfc3339_opts(SecondsFormat::Secs, true),
        tz: tz.name().to_string(),
        sections: Sections {
            study_today: s.today,
            study_courses: s.courses,
            study_assignments: s.assignments,
            study_schedule: s.schedule,
            study_stats: s.stats,
            calendar_list,
            calendar_events,
        },
    })
}

/// Shrink the bulkiest lists until the encoded snapshot fits in `cap` bytes:
/// calendar events first (marked `truncated`), then later schedule days.
pub fn fit(snapshot: Snapshot, cap: usize) -> AppResult<(Snapshot, Vec<u8>)> {
    let mut snap = snapshot;
    for _ in 0..32 {
        let bytes = serde_json::to_vec(&snap)?;
        if bytes.len() <= cap {
            return Ok((snap, bytes));
        }
        let events = &mut snap.sections.calendar_events;
        let days = &mut snap.sections.study_schedule.days;
        if !events.events.is_empty() {
            events.events.truncate(events.events.len() / 2);
            events.truncated = true;
        } else if days.len() > MIN_SCHEDULE_DAYS {
            days.truncate((days.len() / 2).max(MIN_SCHEDULE_DAYS));
            if let Some(last) = days.last() {
                snap.sections.study_schedule.to = last.date.clone();
            }
        } else {
            break;
        }
    }
    Err(AppError::Internal(format!("The connector snapshot is larger than {} KB even after trimming.", cap / 1000)))
}

/// What decides whether a push is needed: the data and where it goes, not
/// when it was built. Hex SHA-256.
pub fn content_hash(snap: &Snapshot, endpoint: &str) -> AppResult<String> {
    let basis = serde_json::to_vec(&json!({
        "schema": snap.schema,
        "tz": snap.tz,
        "sections": snap.sections,
        "endpoint": endpoint,
    }))?;
    let digest = ring::digest::digest(&ring::digest::SHA256, &basis);
    Ok(digest.as_ref().iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
#[path = "snapshot_tests.rs"]
mod tests;
