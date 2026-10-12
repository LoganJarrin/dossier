//! Calendars subscribed by secret iCal address, for school Google Workspace
//! accounts that block third-party apps. The address lives in the keychain
//! (`integrations.ics.<id>`); events are stored like Google's (see
//! `calendars`), so Home, the calendar view and Study's school timetable read
//! them unchanged.

pub mod fetch;
pub mod map;
pub mod parse;
pub mod sync;
pub mod url;

pub use crate::modules::integrations::calendars::ICS_ACCOUNT as ACCOUNT;
