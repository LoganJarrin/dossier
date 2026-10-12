//! Pure mapping from parsed iCal occurrences (`parse`) onto
//! integrations event rows (UTC instants, all-day local days).

use std::collections::HashSet;

use chrono::NaiveDate;
use chrono_tz::Tz;

use crate::modules::integrations::calendars::{EventRow, Source, ICS_ACCOUNT};
use crate::core::text::{fnv1a_hex, truncate_chars};
use crate::core::time::fmt_utc;
use super::parse::{unescape, IcsEvent};

/// A fetched body has to look like a calendar before it replaces anything.
pub fn looks_like_ics(text: &str) -> bool {
    let head: String = text.trim_start_matches('\u{feff}').trim_start().chars().take(64).collect();
    head.to_ascii_uppercase().starts_with("BEGIN:VCALENDAR")
}

/// The feed's own name (`X-WR-CALNAME`), if it carries one.
pub fn calendar_name(text: &str) -> Option<String> {
    text.lines()
        .find_map(|l| l.strip_prefix("X-WR-CALNAME").and_then(|r| r.split_once(':')).map(|(_, v)| v.trim()))
        .map(unescape)
        .map(|v| truncate_chars(v.trim(), 120))
        .filter(|v| !v.is_empty())
}

/// A stable id within one feed: the series UID plus the occurrence's original
/// start, so an edited title or a moved instance keeps its row.
pub fn event_id(e: &IcsEvent) -> String {
    fnv1a_hex(&format!("{}\u{1f}{}", e.uid, e.key))
}

/// One occurrence as a row of the subscription `calendar_id`.
pub fn to_row(e: &IcsEvent, calendar_id: &str, tz: Tz) -> Option<EventRow> {
    let (start, end) = e.bounds(tz);
    let days = if e.all_day() { e.days() } else { None };
    let fmt_day = |d: NaiveDate| d.format("%Y-%m-%d").to_string();
    let title = if e.title.trim().is_empty() { "(no title)".to_string() } else { truncate_chars(&e.title, 300) };
    Some(EventRow {
        source: Source::Ics,
        account: ICS_ACCOUNT.into(),
        calendar_id: calendar_id.to_string(),
        event_id: event_id(e),
        title,
        start_at: fmt_utc(start),
        end_at: fmt_utc(end),
        all_day: e.all_day(),
        start_day: days.map(|(first, _)| fmt_day(first)),
        end_day: days.map(|(_, after)| fmt_day(after)),
        location: Some(e.location.trim()).filter(|l| !l.is_empty()).map(|l| truncate_chars(l, 300)),
        meet_link: None,
        attendees: 0,
        status: "confirmed".into(),
        html_link: None,
        event_type: None,
        updated: None,
    })
}

/// Rows touching the local days `[from, to]`, de-duplicated by id.
pub fn rows_in_window(events: &[IcsEvent], calendar_id: &str, tz: Tz, from: NaiveDate, to: NaiveDate) -> Vec<EventRow> {
    let mut seen = HashSet::new();
    events
        .iter()
        .filter(|e| e.overlaps(tz, from, to))
        .filter_map(|e| to_row(e, calendar_id, tz))
        .filter(|r| seen.insert(r.event_id.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::integrations::ics::parse::{parse_events, Stamp};
    use chrono::Duration;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn timed(uid: &str, at: &str, minutes: i64, title: &str) -> IcsEvent {
        let local = chrono::NaiveDateTime::parse_from_str(at, "%Y-%m-%d %H:%M").unwrap();
        let start = Stamp::Zoned(local, BKK);
        IcsEvent { uid: uid.into(), key: start.key(), start, length: Duration::minutes(minutes), title: title.into(), location: String::new() }
    }

    fn all_day(uid: &str, day: &str, days: i64, title: &str) -> IcsEvent {
        let start = Stamp::Date(d(day));
        IcsEvent { uid: uid.into(), key: start.key(), start, length: Duration::days(days), title: title.into(), location: String::new() }
    }

    const BKK: Tz = chrono_tz::Asia::Bangkok;

    #[test]
    fn recognises_calendars_and_names() {
        assert!(looks_like_ics("\u{feff}BEGIN:VCALENDAR\r\nVERSION:2.0"));
        assert!(looks_like_ics("  begin:vcalendar"));
        assert!(!looks_like_ics("<!doctype html><title>Sign in</title>"));
        let text = "BEGIN:VCALENDAR\r\nX-WR-CALNAME:Grade 11\\, Section B\r\nEND:VCALENDAR";
        assert_eq!(calendar_name(text).as_deref(), Some("Grade 11, Section B"));
        assert_eq!(calendar_name("BEGIN:VCALENDAR\nX-WR-CALNAME:  \n"), None);
    }

    #[test]
    fn timed_events_become_utc_instants() {
        let r = to_row(&timed("u", "2026-10-06 07:45", 80, "English 11 (1)"), "feed", BKK).unwrap();
        assert_eq!((r.start_at.as_str(), r.end_at.as_str()), ("2026-10-06T00:45:00Z", "2026-10-06T02:05:00Z"));
        assert_eq!((r.source, r.account.as_str(), r.calendar_id.as_str()), (Source::Ics, "ics", "feed"));
        assert!(!r.all_day && r.start_day.is_none());
        assert_eq!(r.location, None);
    }

    #[test]
    fn events_past_midnight_end_the_next_day() {
        let r = to_row(&timed("u", "2026-10-06 23:00", 120, "Late"), "feed", BKK).unwrap();
        assert_eq!(r.end_at, "2026-10-06T18:00:00Z");
    }

    #[test]
    fn all_day_events_carry_local_days() {
        let r = to_row(&all_day("h", "2026-10-09", 1, "Holiday"), "feed", BKK).unwrap();
        assert!(r.all_day);
        assert_eq!((r.start_day.as_deref(), r.end_day.as_deref()), (Some("2026-10-09"), Some("2026-10-10")));
        assert_eq!((r.start_at.as_str(), r.end_at.as_str()), ("2026-10-08T17:00:00Z", "2026-10-09T17:00:00Z"));
        let span = to_row(&all_day("b", "2026-10-21", 3, "Break"), "feed", BKK).unwrap();
        assert_eq!((span.start_day.as_deref(), span.end_day.as_deref()), (Some("2026-10-21"), Some("2026-10-24")));
    }

    #[test]
    fn ids_follow_uid_and_instance_and_window_dedupes() {
        let a = timed("u1", "2026-10-06 07:45", 80, "English 11 (1)");
        let renamed = IcsEvent { title: "English 11 (renamed)".into(), ..a.clone() };
        assert_eq!(event_id(&a), event_id(&renamed));
        assert_ne!(event_id(&a), event_id(&timed("u1", "2026-10-13 07:45", 80, "English 11 (1)")));
        assert_ne!(event_id(&a), event_id(&timed("u2", "2026-10-06 07:45", 80, "English 11 (1)")));
        let events = vec![
            a.clone(),
            a,
            all_day("old", "2026-09-01", 1, "Old"),
            all_day("far", "2027-06-01", 1, "Far"),
            all_day("span", "2026-09-27", 5, "Runs into the window"),
        ];
        let rows = rows_in_window(&events, "feed", BKK, d("2026-09-29"), d("2027-02-03"));
        let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles, ["English 11 (1)", "Runs into the window"]);
    }

    #[test]
    fn a_feed_maps_end_to_end_with_stable_ids() {
        let text = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:yearly@google.com\r\nDTSTART;VALUE=DATE:20191104\r\n\
                    DTEND;VALUE=DATE:20191105\r\nRRULE:FREQ=YEARLY\r\nSUMMARY:Founders' Day\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let (from, to) = (d("2026-10-05"), d("2027-02-10"));
        let rows = rows_in_window(&parse_events(text, BKK, from, to), "feed", BKK, from, to);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].start_day.as_deref(), Some("2026-11-04"));
        let again = rows_in_window(&parse_events(text, BKK, from, to), "feed", BKK, from, to);
        assert_eq!(rows[0].event_id, again[0].event_id);
    }

    #[test]
    fn apps_script_classroom_feed_shape() {
        // As served by an Apps Script web app: LF endings, no VTIMEZONE.
        let text = "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//Apps Script//Classroom//EN\nX-WR-CALNAME:Assignments\n\
                    BEGIN:VEVENT\nUID:68123456789@classroom\nDTSTAMP:20261013T010000Z\nDTSTART:20261015T155900Z\n\
                    DTEND:20261015T161400Z\nSUMMARY:✓ Physics worksheet\nEND:VEVENT\n\
                    BEGIN:VEVENT\nUID:68123456790@classroom\nDTSTAMP:20261013T010000Z\nDTSTART;VALUE=DATE:20261016\n\
                    DTEND;VALUE=DATE:20261017\nSUMMARY:No due date · Reading log\nEND:VEVENT\nEND:VCALENDAR\n";
        assert!(looks_like_ics(text));
        assert_eq!(calendar_name(text).as_deref(), Some("Assignments"));
        let (from, to) = (d("2026-10-06"), d("2027-02-13"));
        let rows = rows_in_window(&parse_events(text, BKK, from, to), "feed", BKK, from, to);
        assert_eq!(rows.len(), 2);
        let quiz = rows.iter().find(|r| !r.all_day).unwrap();
        assert_eq!((quiz.start_at.as_str(), quiz.end_at.as_str()), ("2026-10-15T15:59:00Z", "2026-10-15T16:14:00Z"));
        assert_eq!(quiz.title, "✓ Physics worksheet");
        let log = rows.iter().find(|r| r.all_day).unwrap();
        assert_eq!((log.start_day.as_deref(), log.end_day.as_deref()), (Some("2026-10-16"), Some("2026-10-17")));
        assert_eq!(log.title, "No due date · Reading log");
        assert_ne!(quiz.event_id, log.event_id);
    }
}
