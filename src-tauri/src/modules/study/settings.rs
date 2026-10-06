//! Study settings, stored as JSON in the core `settings` table. The Settings
//! page changes the timezone and the reminders switch through [`patch`]
//! (`study_settings_patch`); the other two have their own commands.
//!
//! - `study.timezone`: IANA zone for converting imported calendar times; null = system.
//! - `study.reminders`: bool, default false.
//! - `study.school_calendar`: `{ "account": email, "calendarId": id }` naming the
//!   synced Google calendar (or iCal subscription, account `ics`) that holds the
//!   school timetable; null = use the import.
//! - `study.google_blocks`: `{ "account": email }` to put study blocks on that
//!   account's "Dossier · Study" calendar; null = off (the default).

use chrono_tz::Tz;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::core::error::{AppError, AppResult};

pub const KEY_TIMEZONE: &str = "study.timezone";
pub const KEY_REMINDERS: &str = "study.reminders";
pub const KEY_SCHOOL_CALENDAR: &str = "study.school_calendar";
pub const KEY_GOOGLE_BLOCKS: &str = "study.google_blocks";

/// The Google calendar chosen as the school timetable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchoolCalendar {
    pub account: String,
    pub calendar_id: String,
}

pub fn parse_school_calendar(v: &Value) -> Option<SchoolCalendar> {
    let account = v.get("account")?.as_str()?.trim();
    let calendar_id = v.get("calendarId")?.as_str()?.trim();
    (!account.is_empty() && !calendar_id.is_empty())
        .then(|| SchoolCalendar { account: account.to_string(), calendar_id: calendar_id.to_string() })
}

/// The chosen school calendar, if any. Integrations reads this too, to sync
/// that one calendar further ahead.
pub fn school_calendar(conn: &Connection) -> Option<SchoolCalendar> {
    crate::core::settings::value(conn, KEY_SCHOOL_CALENDAR).as_ref().and_then(parse_school_calendar)
}

pub fn parse_google_blocks(v: &Value) -> Option<String> {
    let account = v.get("account")?.as_str()?.trim();
    crate::core::validate::is_email(account).then(|| account.to_string())
}

/// The Google account study blocks are written to, when that is turned on.
pub fn google_blocks_account(conn: &Connection) -> Option<String> {
    crate::core::settings::value(conn, KEY_GOOGLE_BLOCKS).as_ref().and_then(parse_google_blocks)
}

pub fn system_timezone() -> Option<String> {
    iana_time_zone::get_timezone().ok().filter(|z| z.parse::<Tz>().is_ok())
}

/// The configured zone if valid, else the system zone, else UTC.
pub fn effective_timezone(conn: &Connection) -> Tz {
    crate::core::settings::value(conn, KEY_TIMEZONE)
        .and_then(|v| v.as_str().and_then(|s| s.parse::<Tz>().ok()))
        .or_else(|| system_timezone().and_then(|z| z.parse().ok()))
        .unwrap_or(chrono_tz::UTC)
}

pub fn reminders_enabled(conn: &Connection) -> bool {
    crate::core::settings::value(conn, KEY_REMINDERS).and_then(|v| v.as_bool()).unwrap_or(false)
}

/// The zone chosen in Settings, valid or not; none follows the system.
pub fn configured_timezone(conn: &Connection) -> Option<String> {
    crate::core::settings::value(conn, KEY_TIMEZONE).and_then(|v| v.as_str().map(str::to_string))
}

/// The two settings the Settings page edits in place.
#[derive(Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StudySettings {
    /// None follows the system.
    pub timezone: Option<String>,
    pub reminders: bool,
}

/// The settings to change; a field left out stays as it is.
#[derive(Debug, Default, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StudySettingsPatch {
    /// An IANA zone name; "" follows the system.
    pub timezone: Option<String>,
    pub reminders: Option<bool>,
}

pub fn load(conn: &Connection) -> StudySettings {
    StudySettings { timezone: configured_timezone(conn), reminders: reminders_enabled(conn) }
}

/// Write the fields the patch carries and nothing else. A zone is checked
/// before anything is written, so a refused patch changes nothing.
pub fn patch(conn: &Connection, p: &StudySettingsPatch) -> AppResult<StudySettings> {
    let zone = match p.timezone.as_deref().map(str::trim) {
        None => None,
        Some("") => Some(Value::Null),
        Some(name) => match name.parse::<Tz>() {
            Ok(tz) => Some(Value::from(tz.name())),
            Err(_) => return Err(AppError::invalid(format!("\"{name}\" is not a timezone Dossier knows; pick one from the list."))),
        },
    };
    if let Some(zone) = zone {
        crate::core::settings::put(conn, KEY_TIMEZONE, &zone)?;
    }
    if let Some(on) = p.reminders {
        crate::core::settings::put(conn, KEY_REMINDERS, &on)?;
    }
    Ok(load(conn))
}

#[cfg(test)]
mod tests {
    use super::super::test_conn;
    use super::*;

    fn zone(name: &str) -> StudySettingsPatch {
        StudySettingsPatch { timezone: Some(name.into()), ..Default::default() }
    }

    #[test]
    fn a_patch_writes_only_the_fields_it_carries() {
        let c = test_conn();
        assert_eq!(load(&c), StudySettings { timezone: None, reminders: false });
        assert_eq!(patch(&c, &zone(" Asia/Jakarta ")).unwrap().timezone.as_deref(), Some("Asia/Jakarta"));
        assert_eq!(effective_timezone(&c), chrono_tz::Asia::Jakarta);
        let saved = patch(&c, &StudySettingsPatch { reminders: Some(true), ..Default::default() }).unwrap();
        assert_eq!(saved, StudySettings { timezone: Some("Asia/Jakarta".into()), reminders: true }, "the reminders switch keeps the zone");
        assert_eq!(patch(&c, &zone("")).unwrap(), StudySettings { timezone: None, reminders: true }, "an empty zone follows the system");
    }

    #[test]
    fn an_unknown_zone_is_refused_and_nothing_is_written() {
        let c = test_conn();
        patch(&c, &zone("Europe/Paris")).unwrap();
        assert!(patch(&c, &zone("Mars/Olympus")).is_err());
        assert!(patch(&c, &StudySettingsPatch { timezone: Some("nope".into()), reminders: Some(true) }).is_err());
        assert_eq!(load(&c), StudySettings { timezone: Some("Europe/Paris".into()), reminders: false });
    }
}
