//! Notes and "next week" for the Weekly Review: pages from `notes::activity`,
//! next week's calendar from `integrations::calendars::store` and its tests
//! from `study::summary`.

use chrono::Duration;
use rusqlite::Connection;
use serde::Serialize;

use super::brief::Section;
use crate::core::day::WeekRange;
use crate::core::error::AppResult;
use crate::modules::notes::activity as notes;
use crate::modules::study::summary::{tests_between, UpcomingTest};
use crate::modules::integrations::calendars::store as calendars;
use crate::core::time::local_midnight_utc;

/// Pages listed per group; the counts cover all of them.
const PAGES_SHOWN: i64 = 8;
const EVENTS_SHOWN: usize = 40;

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct NoteRef {
    pub id: String,
    pub title: String,
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct NotesWeek {
    pub created: i64,
    /// Edited this week but created earlier.
    pub edited: i64,
    pub created_pages: Vec<NoteRef>,
    pub edited_pages: Vec<NoteRef>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WeekEvent {
    pub key: String,
    pub title: String,
    pub start_at: String,
    pub end_at: String,
    pub all_day: bool,
    /// Local first day for all-day events.
    pub start_day: Option<String>,
    pub color: String,
    pub calendar_name: String,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct NextWeek {
    pub week_start: String,
    pub events: Vec<WeekEvent>,
    pub event_count: usize,
    pub tests: Vec<UpcomingTest>,
}

// ---- notes ----

fn note_ref(p: notes::PageTitle) -> NoteRef {
    NoteRef { title: if p.title.trim().is_empty() { "Untitled".into() } else { p.title }, id: p.id, icon: p.icon }
}

pub fn notes(c: &Connection, range: &WeekRange) -> AppResult<Section<NotesWeek>> {
    let (from, to) = range.utc_bounds();
    let a = notes::between(c, &from, &to, PAGES_SHOWN)?;
    Ok(Section::ready(NotesWeek {
        created: a.created,
        edited: a.edited,
        created_pages: a.created_pages.into_iter().map(note_ref).collect(),
        edited_pages: a.edited_pages.into_iter().map(note_ref).collect(),
    }))
}

// ---- next week ----

fn events_between(c: &Connection, from: &str, to: &str) -> AppResult<Vec<WeekEvent>> {
    Ok(calendars::visible_events(c, from, to)?
        .into_iter()
        .map(|e| {
            let r = e.row;
            WeekEvent {
                key: r.key(),
                title: if r.title.trim().is_empty() { "(no title)".into() } else { r.title },
                start_at: r.start_at,
                end_at: r.end_at,
                all_day: r.all_day,
                start_day: r.start_day,
                color: e.color,
                calendar_name: e.calendar_name,
            }
        })
        .collect())
}

/// The seven days after the reviewed week: calendar events and tests.
pub fn next_week(c: &Connection, range: &WeekRange) -> AppResult<Section<NextWeek>> {
    let next = range.next();
    let tests = tests_between(c, next.monday, next.sunday)?;
    let connected = calendars::connected(c)?;
    let mut events = if connected {
        let to = local_midnight_utc(next.monday + Duration::days(7));
        events_between(c, &local_midnight_utc(next.monday), &to)?
    } else {
        Vec::new()
    };
    let event_count = events.len();
    events.truncate(EVENTS_SHOWN);
    let data = NextWeek { week_start: crate::core::day::fmt(next.monday), events, event_count, tests };
    Ok(if connected {
        Section::ready(data)
    } else {
        Section::ready_with_hint(Some(data), "Connect Google or Cal.com in Settings to see next week's calendar.")
    })
}
