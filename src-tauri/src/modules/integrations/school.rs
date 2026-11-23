//! What integrations needs to know about the owner's school: which calendar
//! is the timetable (synced further ahead, and a hint for school mail
//! domains) and the timezone feeds are read in. Study owns those settings and
//! registers a provider at startup, so integrations never imports Study.
//! Without one (unit tests, or before setup) there is no school calendar and
//! the system timezone is used.

use std::sync::RwLock;

use chrono_tz::Tz;
use rusqlite::Connection;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchoolCalendar {
    pub account: String,
    pub calendar_id: String,
    /// Days ahead to sync it (more than other calendars' 30).
    pub ahead_days: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Context {
    pub calendar: Option<SchoolCalendar>,
    pub timezone: Tz,
}

pub type Provider = fn(&Connection) -> Context;

static PROVIDER: RwLock<Option<Provider>> = RwLock::new(None);

pub fn provide(provider: Provider) {
    match PROVIDER.write() {
        Ok(mut p) => *p = Some(provider),
        Err(_) => log::warn!("school context: lock poisoned, provider not registered"),
    }
}

pub fn context(c: &Connection) -> Context {
    match PROVIDER.read().ok().and_then(|p| *p) {
        Some(provider) => provider(c),
        None => Context { calendar: None, timezone: system_timezone() },
    }
}

fn system_timezone() -> Tz {
    iana_time_zone::get_timezone().ok().and_then(|z| z.parse().ok()).unwrap_or(chrono_tz::UTC)
}
