//! Every calendar Dossier reads, whatever it came from: Google calendars,
//! iCal subscriptions and Cal.com bookings share one events table and one
//! store (`store`, `subscriptions`). The transports (`google::calendar`,
//! `ics`, `calcom`) only fetch and map onto [`EventRow`]; everything that
//! differs per source in storage is decided here, from [`Source`].

pub mod store;
pub mod subscriptions;

use std::fmt;

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use serde::{Deserialize, Serialize};

/// The `account` iCal subscriptions use wherever a Google account email would
/// go. It has no `@`, so it can never collide with one.
pub const ICS_ACCOUNT: &str = "ics";

/// Cal.com bookings form one pseudo-calendar under one pseudo-account.
pub const CALCOM_ACCOUNT: &str = "cal.com";
pub const CALCOM_CALENDAR_ID: &str = "calcom";
pub const CALCOM_NAME: &str = "Cal.com";
pub const CALCOM_COLOR: &str = "#a78bfa";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Google,
    Calcom,
    Ics,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Google => "google",
            Source::Calcom => "calcom",
            Source::Ics => "ics",
        }
    }

    pub fn parse(s: &str) -> Option<Source> {
        match s {
            "google" => Some(Source::Google),
            "calcom" => Some(Source::Calcom),
            "ics" => Some(Source::Ics),
            _ => None,
        }
    }
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl ToSql for Source {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(self.as_str()))
    }
}

impl FromSql for Source {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let s = value.as_str()?;
        Source::parse(s).ok_or_else(|| FromSqlError::Other(format!("unknown calendar source {s}").into()))
    }
}

/// Colours handed to new accounts and subscriptions in order (match the chart tokens).
const PALETTE: [&str; 6] = ["#4f8ff7", "#3ecf8e", "#fb923c", "#f472b6", "#f0b429", "#22d3ee"];

pub fn color_for(index: usize) -> &'static str {
    PALETTE[index % PALETTE.len()]
}

/// A Google account email, or the iCal pseudo-account.
pub fn is_calendar_account(account: &str) -> bool {
    account == ICS_ACCOUNT || crate::core::validate::is_email(account)
}

/// One calendar as Google lists it.
#[derive(Debug, Clone)]
pub struct CalendarMeta {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
    pub primary: bool,
    pub selected: bool,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CalendarInfo {
    pub account: String,
    pub calendar_id: String,
    pub name: String,
    pub color: Option<String>,
    pub is_primary: bool,
    pub visible: bool,
}

/// One stored event. `start_at`/`end_at` are RFC 3339 UTC; all-day events
/// also carry local days (`end_day` exclusive).
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct EventRow {
    pub source: Source,
    pub account: String,
    pub calendar_id: String,
    pub event_id: String,
    pub title: String,
    pub start_at: String,
    pub end_at: String,
    pub all_day: bool,
    pub start_day: Option<String>,
    pub end_day: Option<String>,
    pub location: Option<String>,
    pub meet_link: Option<String>,
    pub attendees: i64,
    pub status: String,
    pub html_link: Option<String>,
    pub event_type: Option<String>,
    pub updated: Option<String>,
}

impl EventRow {
    /// Unique across every source: `source:account:calendar:event`.
    pub fn key(&self) -> String {
        format!("{}:{}:{}:{}", self.source, self.account, self.calendar_id, self.event_id)
    }
}

/// An event on a visible calendar, with that calendar's colour and name.
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct VisibleEvent {
    #[serde(flatten)]
    pub row: EventRow,
    pub color: String,
    pub calendar_name: String,
}

/// One calendar's name and last sync window, for read-only consumers (Study).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarSync {
    pub name: String,
    pub synced_at: Option<String>,
    pub synced_from: Option<String>,
    pub synced_to: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_round_trip_through_text() {
        for s in [Source::Google, Source::Calcom, Source::Ics] {
            assert_eq!(Source::parse(s.as_str()), Some(s));
            assert_eq!(serde_json::to_string(&s).unwrap(), format!("\"{}\"", s.as_str()));
        }
        assert_eq!(Source::parse("other"), None);
    }

    #[test]
    fn palette_cycles() {
        assert_eq!(color_for(0), "#4f8ff7");
        assert_eq!(color_for(6), "#4f8ff7");
    }

    #[test]
    fn calendar_accounts_are_emails_or_ics() {
        assert!(is_calendar_account("me@x.com"));
        assert!(is_calendar_account(ICS_ACCOUNT));
        assert!(!is_calendar_account("cal.com"));
    }
}
