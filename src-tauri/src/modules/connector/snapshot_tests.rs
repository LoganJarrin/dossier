use chrono::{DateTime, Utc};
use serde_json::Value;

use super::*;
use crate::modules::connector::format;
use crate::modules::connector::model::CalendarEvent;
use crate::modules::study::test_conn;
use crate::core::day;

fn now() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-10-06T03:00:00Z").unwrap().with_timezone(&Utc)
}

fn seed_calendar(c: &rusqlite::Connection) {
    c.execute_batch(
        "INSERT INTO integrations_google_accounts(email) VALUES ('owner@example.com');
         INSERT INTO integrations_calendars(account, calendar_id, name, is_primary, visible) VALUES
           ('owner@example.com', 'owner@example.com', 'owner@example.com', 1, 1),
           ('owner@example.com', 'team', 'Team', 0, 1),
           ('owner@example.com', 'hidden', 'Hidden', 0, 0);
         INSERT INTO integrations_events(source, account, calendar_id, event_id, title, start_at, end_at, location, meet_link, html_link, attendees, status) VALUES
           ('google', 'owner@example.com', 'owner@example.com', 'e1', 'Dentist', '2026-10-07T09:30:00Z', '2026-10-07T10:15:00Z', 'Clinic', 'https://meet.google.com/abc', 'https://calendar.google.com/x', 3, 'confirmed'),
           ('google', 'owner@example.com', 'team', 'e2', 'Cancelled sync', '2026-10-08T09:00:00Z', '2026-10-08T10:00:00Z', NULL, NULL, NULL, 0, 'cancelled'),
           ('google', 'owner@example.com', 'hidden', 'e3', 'Secret meeting', '2026-10-08T09:00:00Z', '2026-10-08T10:00:00Z', NULL, NULL, NULL, 0, 'confirmed'),
           ('google', 'owner@example.com', 'team', 'e4', 'Far future', '2027-03-01T09:00:00Z', '2027-03-01T10:00:00Z', NULL, NULL, NULL, 0, 'confirmed');
         INSERT INTO integrations_events(source, account, calendar_id, event_id, title, start_at, end_at, all_day, start_day, end_day) VALUES
           ('google', 'owner@example.com', 'team', 'e5', 'Holiday', '2026-10-09T00:00:00Z', '2026-10-11T00:00:00Z', 1, '2026-10-09', '2026-10-11');",
    )
    .unwrap();
}

fn snapshot_value() -> (Snapshot, Value) {
    let c = test_conn();
    seed_calendar(&c);
    let snap = build_in(&c, now(), chrono_tz::UTC).unwrap();
    let v = serde_json::to_value(&snap).unwrap();
    (snap, v)
}

fn keys(v: &Value) -> Vec<String> {
    v.as_object().unwrap().keys().cloned().collect()
}

/// Every object key anywhere in `v`.
fn all_keys(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            for (k, child) in m {
                out.push(k.clone());
                all_keys(child, out);
            }
        }
        Value::Array(a) => a.iter().for_each(|x| all_keys(x, out)),
        _ => {}
    }
}

#[test]
fn envelope_is_versioned_and_sections_are_exactly_study_and_calendar() {
    let (_, v) = snapshot_value();
    let mut root = keys(&v);
    root.sort();
    assert_eq!(root, ["generatedAt", "schema", "sections", "tz"]);
    assert_eq!(v["schema"], 1);
    assert_eq!(v["tz"], "UTC");
    assert_eq!(v["generatedAt"], "2026-10-06T03:00:00Z");
    let mut sections = keys(&v["sections"]);
    sections.sort();
    let mut expected: Vec<String> = SECTION_NAMES.iter().map(|s| s.to_string()).collect();
    expected.sort();
    assert_eq!(sections, expected);
    assert!(sections.iter().all(|s| s.starts_with("study_") || s.starts_with("calendar_")));
}

#[test]
fn nothing_identifying_or_out_of_scope_leaks() {
    let (_, v) = snapshot_value();
    let mut ks = Vec::new();
    all_keys(&v, &mut ks);
    for forbidden in ["account", "email", "calendarId", "eventId", "meetLink", "htmlLink", "attendees", "import", "notes", "mail", "token", "secret"] {
        assert!(!ks.iter().any(|k| k == forbidden), "{forbidden} must not appear");
    }
    let text = v.to_string();
    assert!(!text.contains("owner@example.com"), "account addresses never leave Dossier");
    assert!(!text.contains("meet.google.com") && !text.contains("calendar.google.com/x"));
    assert!(!text.contains("Secret meeting"), "hidden calendars are not shared");
}

#[test]
fn study_today_and_schedule_cover_the_right_days() {
    let (snap, _) = snapshot_value();
    let s = &snap.sections;
    assert_eq!(s.study_today.date, "2026-10-06");
    assert_eq!(s.study_today.weekday, "Tuesday");
    assert!(!s.study_today.blocks.is_empty());
    assert_eq!(s.study_schedule.days.len() as i64, study::SCHEDULE_DAYS);
    assert_eq!(s.study_schedule.from, "2026-10-06");
    assert_eq!(s.study_schedule.to, "2026-12-04");
    assert!(s.study_schedule.days.iter().all(|d| d.next_test.is_none()));
    assert_eq!(s.study_stats.recent_completion.len(), 7);
    assert_eq!(s.study_stats.sat.weekly.len(), 12);
}

#[test]
fn assignments_window_is_bounded_and_overdue_means_unscored() {
    let c = test_conn();
    c.execute_batch(
        "INSERT INTO study_assessments(course_id, day, standard) SELECT id, '2026-10-09', 'Unit 2' FROM study_courses WHERE kind = 'precalc';
         INSERT INTO study_assessments(course_id, day, standard) SELECT id, '2027-06-01', 'Too far' FROM study_courses WHERE kind = 'precalc';
         INSERT INTO study_assessments(course_id, day, standard) SELECT id, '2026-09-30', 'Waiting' FROM study_courses WHERE kind = 'physics';
         INSERT INTO study_assessments(course_id, day, standard, score_text, score_num) SELECT id, '2026-09-29', 'Scored', '3', 3 FROM study_courses WHERE kind = 'physics';",
    )
    .unwrap();
    let snap = build_in(&c, now(), chrono_tz::UTC).unwrap();
    let a = &snap.sections.study_assignments;
    assert_eq!((a.from.as_str(), a.to.as_str()), ("2026-10-06", "2027-02-03"));
    assert!(a.upcoming.iter().any(|x| x.title == "Unit 2" && x.in_days == 3 && x.kind == "assessment"));
    assert!(a.upcoming.iter().all(|x| x.date.as_str() <= a.to.as_str() && x.in_days >= 0));
    assert!(!a.upcoming.iter().any(|x| x.title == "Too far"));
    assert_eq!(a.overdue.len(), 1);
    assert_eq!(a.overdue[0].title, "Waiting");
    assert!(a.overdue[0].in_days < 0);
}

#[test]
fn calendar_window_names_and_times() {
    let (snap, _) = snapshot_value();
    let list = &snap.sections.calendar_list.calendars;
    assert_eq!(list, &vec!["Primary calendar".to_string(), "Team".to_string()]);
    let ev = &snap.sections.calendar_events;
    assert_eq!((ev.from.as_str(), ev.to.as_str()), ("2026-09-29", "2026-12-07"));
    assert!(!ev.truncated);
    let titles: Vec<&str> = ev.events.iter().map(|e| e.title.as_str()).collect();
    assert_eq!(titles, ["Dentist", "Holiday"], "cancelled, hidden and out-of-window events are dropped");
    let dentist = &ev.events[0];
    assert_eq!(dentist.calendar, "Primary calendar");
    assert_eq!(dentist.time_label, "9:30 AM – 10:15 AM");
    assert_eq!(dentist.start, "2026-10-07T09:30:00+00:00");
    assert_eq!(dentist.location.as_deref(), Some("Clinic"));
    let holiday = &ev.events[1];
    assert!(holiday.all_day);
    assert_eq!((holiday.date.as_str(), holiday.end_date.as_str()), ("2026-10-09", "2026-10-10"));
    assert_eq!(holiday.time_label, "All day");
}

#[test]
fn times_follow_the_owner_timezone() {
    let c = test_conn();
    seed_calendar(&c);
    let snap = build_in(&c, now(), chrono_tz::Asia::Jakarta).unwrap();
    assert_eq!(snap.tz, "Asia/Jakarta");
    let dentist = snap.sections.calendar_events.events.iter().find(|e| e.title == "Dentist").unwrap();
    assert_eq!(dentist.time_label, "4:30 PM – 5:15 PM");
    assert_eq!(dentist.start, "2026-10-07T16:30:00+07:00");
}

fn filler(i: usize) -> CalendarEvent {
    CalendarEvent {
        calendar: "Team".into(),
        title: format!("Event {i} {}", "x".repeat(200)),
        all_day: false,
        date: "2026-10-07".into(),
        end_date: "2026-10-07".into(),
        start: "2026-10-07T09:00:00+00:00".into(),
        end: "2026-10-07T10:00:00+00:00".into(),
        time_label: "9:00 AM – 10:00 AM".into(),
        location: None,
        status: "confirmed".into(),
    }
}

#[test]
fn size_cap_trims_events_first_and_fails_when_impossible() {
    let (mut snap, _) = snapshot_value();
    snap.sections.calendar_events.events = (0..20_000).map(filler).collect();
    let (fitted, bytes) = fit(snap.clone(), MAX_BYTES).unwrap();
    assert!(bytes.len() <= MAX_BYTES);
    assert!(fitted.sections.calendar_events.truncated);
    assert!(fitted.sections.calendar_events.events.len() < 20_000);
    assert_eq!(fitted.sections.study_schedule.days.len() as i64, study::SCHEDULE_DAYS, "schedule kept while events can shrink");
    assert!(fit(snap, 500).is_err());
}

#[test]
fn small_snapshots_pass_through_untouched() {
    let (snap, _) = snapshot_value();
    let (fitted, bytes) = fit(snap.clone(), MAX_BYTES).unwrap();
    assert_eq!(bytes, serde_json::to_vec(&snap).unwrap());
    assert!(!fitted.sections.calendar_events.truncated);
}

#[test]
fn hash_ignores_build_time_but_not_data_or_destination() {
    let (snap, _) = snapshot_value();
    let a = content_hash(&snap, "https://a.vercel.app").unwrap();
    let mut later = snap.clone();
    later.generated_at = "2026-10-06T03:15:00Z".into();
    assert_eq!(a, content_hash(&later, "https://a.vercel.app").unwrap());
    assert_ne!(a, content_hash(&snap, "https://b.vercel.app").unwrap());
    let mut changed = snap.clone();
    changed.sections.study_today.broke = "phone".into();
    assert_ne!(a, content_hash(&changed, "https://a.vercel.app").unwrap());
    assert_eq!(a.len(), 64);
}

#[test]
fn local_today_uses_the_timezone() {
    let late = DateTime::parse_from_rfc3339("2026-10-06T20:00:00Z").unwrap().with_timezone(&Utc);
    assert_eq!(day::fmt(local_today(late, chrono_tz::UTC)), "2026-10-06");
    assert_eq!(day::fmt(local_today(late, chrono_tz::Asia::Jakarta)), "2026-10-07");
}

#[test]
fn twelve_hour_labels_and_safe_names() {
    assert_eq!(format::hm_12("07:45").as_deref(), Some("7:45 AM"));
    assert_eq!(format::hm_12("13:05").as_deref(), Some("1:05 PM"));
    assert_eq!(format::hm_12("00:00").as_deref(), Some("12:00 AM"));
    assert_eq!(format::hm_12(""), None);
    assert_eq!(format::time_label("", ""), "All day");
    assert_eq!(format::time_label("07:45", "09:05"), "7:45 AM – 9:05 AM");
    assert_eq!(format::time_label("07:45", ""), "7:45 AM");
    assert_eq!(format::calendar_name("me@x.com", true), "Primary calendar");
    assert_eq!(format::calendar_name("group@x.com", false), "Shared calendar");
    assert_eq!(format::calendar_name("  ", false), "Calendar");
    let names = format::dedupe_names(&["A".into(), "A".into(), "B".into(), "A".into()]);
    assert_eq!(names, ["A", "A (2)", "B", "A (3)"]);
    assert_eq!(format::clip("abcdef", 4), "abc…");
}
