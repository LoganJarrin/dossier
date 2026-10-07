use super::super::test_conn;
use super::*;

const JKT: Tz = chrono_tz::Asia::Jakarta;
const LA: Tz = chrono_tz::America::Los_Angeles;

fn timed(start: &str, end: &str, title: &str) -> EventRow {
    EventRow {
        source: crate::modules::integrations::calendars::Source::Google,
        account: "me@school.org".into(),
        calendar_id: "school".into(),
        event_id: format!("{title}{start}"),
        title: title.into(),
        start_at: start.into(),
        end_at: end.into(),
        all_day: false,
        start_day: None,
        end_day: None,
        location: Some("B-12".into()),
        meet_link: None,
        attendees: 0,
        status: "confirmed".into(),
        html_link: None,
        event_type: None,
        updated: None,
    }
}

fn all_day(start_day: &str, end_day: Option<&str>, title: &str) -> EventRow {
    EventRow {
        all_day: true,
        start_day: Some(start_day.into()),
        end_day: end_day.map(Into::into),
        location: None,
        // Integrations places all-day events at the system's local midnight;
        // the mapping must ignore these and use the local days.
        start_at: "2026-10-08T17:00:00Z".into(),
        end_at: "2026-10-09T17:00:00Z".into(),
        ..timed("", "", title)
    }
}

fn ev(day: &str, s: &str, e: &str, t: &str, l: &str) -> CalEvent {
    CalEvent { day: day.into(), start: s.into(), end: e.into(), title: t.into(), location: l.into() }
}

#[test]
fn timed_events_convert_utc_into_the_study_zone() {
    let row = timed("2026-10-06T00:45:00Z", "2026-10-06T02:05:00Z", "English 11 (1)");
    assert_eq!(map_row(&row, JKT), vec![ev("2026-10-06", "07:45", "09:05", "English 11 (1)", "B-12")]);
}

#[test]
fn utc_day_and_local_day_differ_across_midnight() {
    // 23:30 UTC on the 6th is 06:30 on the 7th in Jakarta…
    let row = timed("2026-10-06T23:30:00Z", "2026-10-07T00:50:00Z", "Physics (2)");
    assert_eq!(map_row(&row, JKT)[0], ev("2026-10-07", "06:30", "07:50", "Physics (2)", "B-12"));
    // …and 02:00 UTC on the 7th is 19:00 on the 6th in Los Angeles (PDT).
    let row = timed("2026-10-07T02:00:00Z", "2026-10-07T03:00:00Z", "Study group");
    assert_eq!(map_row(&row, LA)[0], ev("2026-10-06", "19:00", "20:00", "Study group", "B-12"));
}

#[test]
fn an_event_running_past_local_midnight_ends_at_2359() {
    // 22:00–01:00 in Jakarta.
    let row = timed("2026-10-06T15:00:00Z", "2026-10-06T18:00:00Z", "Overnight trip");
    assert_eq!(map_row(&row, JKT), vec![ev("2026-10-06", "22:00", "23:59", "Overnight trip", "B-12")]);
}

#[test]
fn all_day_events_use_their_local_days() {
    let one = map_row(&all_day("2026-10-09", Some("2026-10-10"), "Office"), JKT);
    assert_eq!(one, vec![ev("2026-10-09", "", "", "Office", "")]);
    assert_eq!(map_row(&all_day("2026-10-09", Some("2026-10-10"), "Office"), LA), one, "zone does not move all-day events");

    let days: Vec<String> = map_row(&all_day("2026-10-12", Some("2026-10-15"), "Exam week"), JKT).into_iter().map(|e| e.day).collect();
    assert_eq!(days, vec!["2026-10-12", "2026-10-13", "2026-10-14"]);

    let missing_end = map_row(&all_day("2026-10-09", None, "PD day"), JKT);
    assert_eq!(missing_end.len(), 1);
    assert!(map_row(&all_day("not a day", None, "x"), JKT).is_empty());
}

fn sync(name: &str) -> CalendarSync {
    CalendarSync { name: name.into(), synced_at: None, synced_from: None, synced_to: None }
}

fn school() -> SchoolCalendar {
    SchoolCalendar { account: "me@school.org".into(), calendar_id: "school".into() }
}

#[test]
fn source_selection_falls_back_to_the_import() {
    assert_eq!(select(None, None), Source::Imported);
    assert_eq!(select(None, Some(sync("School"))), Source::Imported);
    assert_eq!(select(Some(school()), None), Source::Imported, "a disconnected calendar falls back");
    assert_eq!(select(Some(school()), Some(sync("School"))), Source::Google(school(), sync("School")));
}

fn set(c: &Connection, key: &str, json: &str) {
    c.execute(
        "INSERT INTO settings(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        rusqlite::params![key, json],
    )
    .unwrap();
}

fn seed_google(c: &Connection) {
    c.execute_batch(
        "INSERT INTO integrations_google_accounts(email) VALUES ('me@school.org');
         INSERT INTO integrations_calendars(account, calendar_id, name, visible, synced_at, synced_from, synced_to)
           VALUES ('me@school.org', 'school', 'Timetable', 0,
                   '2026-10-06T01:00:00Z', '2026-09-29T01:00:00Z', '2027-02-03T01:00:00Z');
         INSERT INTO integrations_events(source, account, calendar_id, event_id, title, start_at, end_at, all_day, start_day, end_day, location)
           VALUES ('google', 'me@school.org', 'school', 'p1', 'English 11 (1)', '2026-10-06T00:45:00Z', '2026-10-06T02:05:00Z', 0, NULL, NULL, 'B-12'),
                  ('google', 'me@school.org', 'school', 'off', 'Office', '2026-10-05T17:00:00Z', '2026-10-06T17:00:00Z', 1, '2026-10-06', '2026-10-07', NULL),
                  ('google', 'me@school.org', 'other', 'x', 'Dentist', '2026-10-06T03:00:00Z', '2026-10-06T04:00:00Z', 0, NULL, NULL, NULL);",
    )
    .unwrap();
}

#[test]
fn reads_the_chosen_google_calendar_or_the_import() {
    let mut c = test_conn();
    set(&c, settings::KEY_TIMEZONE, "\"Asia/Jakarta\"");
    store::store_batch(&mut c, "ics", "x.ics", "2026-10-01", "Asia/Jakarta", &[ev("2026-10-06", "08:00", "09:00", "Imported (1)", "")])
        .unwrap();
    seed_google(&c);

    // Nothing chosen: the import, as before.
    assert_eq!(events(&c, "2026-10-06", "2026-10-06").unwrap()[0].title, "Imported (1)");
    assert_eq!(status(&c, day::parse("2026-10-06").unwrap()).unwrap().unwrap().source, "ics");

    // Chosen and synced: live Google events of that calendar only, hidden or not.
    set(&c, settings::KEY_SCHOOL_CALENDAR, r#"{"account":"me@school.org","calendarId":"school"}"#);
    let got = events(&c, "2026-10-06", "2026-10-06").unwrap();
    assert_eq!(got, vec![ev("2026-10-06", "", "", "Office", ""), ev("2026-10-06", "07:45", "09:05", "English 11 (1)", "B-12")]);
    assert!(events(&c, "2026-10-07", "2026-10-07").unwrap().is_empty());
    assert_eq!(last_day(&c).unwrap(), "2027-02-02");
    let st = status(&c, day::parse("2026-10-06").unwrap()).unwrap().unwrap();
    assert_eq!((st.source.as_str(), st.file_name.as_str(), st.account.as_str()), ("google", "Timetable", "me@school.org"));
    assert_eq!((st.first_day.as_str(), st.last_day.as_str(), st.imported_on.as_str()), ("2026-09-29", "2027-02-02", "2026-10-06"));
    assert_eq!(st.event_count, 2);
    assert!(!st.stale);

    // A calendar integrations no longer knows: back to the import.
    set(&c, settings::KEY_SCHOOL_CALENDAR, r#"{"account":"gone@school.org","calendarId":"school"}"#);
    assert_eq!(events(&c, "2026-10-06", "2026-10-06").unwrap()[0].title, "Imported (1)");
}

#[test]
fn a_chosen_calendar_not_yet_synced_claims_nothing() {
    let c = test_conn();
    c.execute_batch(
        "INSERT INTO integrations_google_accounts(email) VALUES ('me@school.org');
         INSERT INTO integrations_calendars(account, calendar_id, name) VALUES ('me@school.org', 'school', 'Timetable');",
    )
    .unwrap();
    set(&c, settings::KEY_SCHOOL_CALENDAR, r#"{"account":"me@school.org","calendarId":"school"}"#);
    assert_eq!(last_day(&c).unwrap(), "");
    let st = status(&c, day::parse("2026-10-06").unwrap()).unwrap().unwrap();
    assert_eq!((st.source.as_str(), st.event_count, st.stale), ("google", 0, false));
}

#[test]
fn malformed_setting_is_ignored() {
    assert_eq!(settings::parse_school_calendar(&serde_json::json!({"account": "", "calendarId": "x"})), None);
    assert_eq!(settings::parse_school_calendar(&serde_json::json!(null)), None);
    assert_eq!(settings::parse_school_calendar(&serde_json::json!({"account": "a@b.c", "calendarId": "x"})).unwrap().calendar_id, "x");
}

#[test]
fn an_ical_subscription_works_as_the_school_calendar() {
    let c = test_conn();
    set(&c, settings::KEY_TIMEZONE, "\"Asia/Jakarta\"");
    c.execute_batch(
        "INSERT INTO integrations_ics_calendars(id, name, host, visible, synced_at, synced_from, synced_to)
           VALUES ('feed1', 'School feed', 'calendar.google.com', 0,
                   '2026-10-06T01:00:00Z', '2026-09-29T01:00:00Z', '2027-02-03T01:00:00Z');
         INSERT INTO integrations_events(source, account, calendar_id, event_id, title, start_at, end_at, all_day, location)
           VALUES ('ics', 'ics', 'feed1', 'h1', 'English 11 (1)', '2026-10-06T00:45:00Z', '2026-10-06T02:05:00Z', 0, 'B-12');",
    )
    .unwrap();
    set(&c, settings::KEY_SCHOOL_CALENDAR, r#"{"account":"ics","calendarId":"feed1"}"#);
    let got = events(&c, "2026-10-06", "2026-10-06").unwrap();
    assert_eq!(got, vec![ev("2026-10-06", "07:45", "09:05", "English 11 (1)", "B-12")]);
    let st = status(&c, day::parse("2026-10-06").unwrap()).unwrap().unwrap();
    assert_eq!((st.source.as_str(), st.file_name.as_str(), st.event_count), ("ical-url", "School feed", 1));
    assert_eq!(last_day(&c).unwrap(), "2027-02-02");
}
