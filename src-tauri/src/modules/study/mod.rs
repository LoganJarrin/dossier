//! study module: a study plan tracker (ported from an earlier web tracker) in local-first Rust + SQLite.
//! Owns its tables (migrations named `study_NNN_*`) and commands (named `study_*`).
//! See docs/ARCHITECTURE.md.

pub(crate) mod agenda;
pub(crate) mod calendar;
pub mod cmd_build;
pub mod cmd_calendar;
pub mod cmd_content;
pub mod cmd_courses;
pub mod cmd_edit;
pub mod cmd_gcal;
pub mod cmd_io;
pub mod cmd_sat;
pub mod cmd_today;
pub mod cmd_tutor;
pub(crate) mod content;
pub(crate) mod dataset;
pub(crate) mod dataset_write;
pub(crate) mod domain;
pub(crate) mod export;
pub(crate) mod gcal_map;
pub(crate) mod gcal_store;
pub(crate) mod gcal_sync;
pub(crate) mod guards;
pub(crate) mod ics;
pub(crate) mod import_sources;
pub(crate) mod plan;
pub(crate) mod practice;
pub(crate) mod reminders;
pub(crate) mod schedule;
pub(crate) mod schema;
pub(crate) mod school_source;
pub(crate) mod search;
pub(crate) mod seed;
pub(crate) mod settings;
pub(crate) mod stats;
pub(crate) mod store;
pub(crate) mod summary;
pub(crate) mod tutor_log;
pub(crate) mod tutor_parse;
pub(crate) mod tutor_retry;
pub(crate) mod vocab;
pub(crate) mod write;

use crate::core::db::{Db, Migration};
use crate::core::error::AppResult;

pub const MIGRATIONS: &[Migration] = schema::MIGRATIONS;

/// Called from `lib.rs` setup after migrations: seed the plan, start
/// reminders and the (opt-in) Google Calendar sync of study blocks.
pub fn setup(app: &tauri::AppHandle, db: &Db) -> AppResult<()> {
    db.with(|c| seed::run(c).map(|_| ()))?;
    reminders::spawn(app.clone(), db.clone());
    gcal_sync::spawn(db.clone());
    crate::modules::integrations::accounts::hooks::on_account_removed("study", std::sync::Arc::new(gcal_store::forget_calendar));
    crate::modules::integrations::school::provide(school_context);
    Ok(())
}

/// The school timetable needs a term's worth of upcoming classes and tests.
const SCHOOL_CALENDAR_AHEAD_DAYS: i64 = 120;

/// What integrations reads from Study's settings: the school calendar to sync
/// further ahead (and take school mail domains from), and the timezone.
fn school_context(c: &rusqlite::Connection) -> crate::modules::integrations::school::Context {
    use crate::modules::integrations::school::{Context, SchoolCalendar};
    Context {
        calendar: settings::school_calendar(c).map(|s| SchoolCalendar {
            account: s.account,
            calendar_id: s.calendar_id,
            ahead_days: SCHOOL_CALENDAR_AHEAD_DAYS,
        }),
        timezone: settings::effective_timezone(c),
    }
}

/// A migrated, seeded in-memory database for unit tests.
#[cfg(test)]
pub(crate) fn test_conn() -> rusqlite::Connection {
    let mut c = crate::modules::test_conn();
    seed::run(&mut c).unwrap();
    c
}
