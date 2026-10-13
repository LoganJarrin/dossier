//! Google-style feeds: recurrence, overrides, zones, spans and bounds.

use super::*;

const LA: Tz = chrono_tz::America::Los_Angeles;
const JAKARTA: Tz = chrono_tz::Asia::Jakarta;

/// A feed shaped like Google's secret iCal export.
fn feed(events: &[&str]) -> String {
    let body: Vec<String> = events.iter().map(|e| format!("BEGIN:VEVENT\r\n{e}\r\nEND:VEVENT")).collect();
    format!(
        "BEGIN:VCALENDAR\r\nPRODID:-//Google Inc//Google Calendar 70.9054//EN\r\nVERSION:2.0\r\nCALSCALE:GREGORIAN\r\n\
         METHOD:PUBLISH\r\nX-WR-CALNAME:Official School Calendar\r\nX-WR-TIMEZONE:America/Los_Angeles\r\n\
         BEGIN:VTIMEZONE\r\nTZID:America/Los_Angeles\r\nX-LIC-LOCATION:America/Los_Angeles\r\n\
         BEGIN:DAYLIGHT\r\nTZOFFSETFROM:-0800\r\nTZOFFSETTO:-0700\r\nTZNAME:PDT\r\nDTSTART:19700308T020000\r\n\
         RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU\r\nEND:DAYLIGHT\r\nBEGIN:STANDARD\r\nTZOFFSETFROM:-0700\r\n\
         TZOFFSETTO:-0800\r\nTZNAME:PST\r\nDTSTART:19701101T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\r\n\
         END:STANDARD\r\nEND:VTIMEZONE\r\n{}\r\nEND:VCALENDAR\r\n",
        body.join("\r\n")
    )
}

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

/// A sync window: 2026-10-05 … 2027-02-10.
fn in_window(text: &str, tz: Tz) -> Vec<IcsEvent> {
    parse_events(text, tz, d(2026, 10, 5), d(2027, 2, 10))
}

fn rows(text: &str, tz: Tz) -> Vec<CalEvent> {
    in_window(text, tz).iter().flat_map(|e| to_cal_events(e, tz)).collect()
}

fn days(rows: &[CalEvent], title: &str) -> Vec<String> {
    rows.iter().filter(|r| r.title == title).map(|r| r.day.clone()).collect()
}

#[test]
fn yearly_series_that_began_years_ago_reach_the_window() {
    let text = feed(&[
        "DTSTART;VALUE=DATE:20191104\r\nDTEND;VALUE=DATE:20191105\r\nRRULE:FREQ=YEARLY\r\nUID:founders@google.com\r\nSUMMARY:Founders' Day",
        "DTSTART;TZID=America/Los_Angeles:20190121T080000\r\nDTEND;TZID=America/Los_Angeles:20190121T090000\r\n\
         RRULE:FREQ=YEARLY;BYMONTH=1;BYDAY=3MO\r\nUID:mlk@google.com\r\nSUMMARY:MLK Assembly",
        "DTSTART;VALUE=DATE:20151225\r\nDTEND;VALUE=DATE:20151226\r\nRRULE:FREQ=YEARLY;BYMONTH=12;BYMONTHDAY=25\r\nUID:x@google.com\r\nSUMMARY:Christmas",
    ]);
    let r = rows(&text, LA);
    assert_eq!(days(&r, "Founders' Day"), ["2026-11-04"]);
    assert_eq!(days(&r, "MLK Assembly"), ["2027-01-18"]);
    assert_eq!(days(&r, "Christmas"), ["2026-12-25"]);
    let mlk = r.iter().find(|e| e.title == "MLK Assembly").unwrap();
    assert_eq!((mlk.start.as_str(), mlk.end.as_str()), ("08:00", "09:00"));
}

#[test]
fn monthly_rules_with_ordinals_monthdays_and_setpos() {
    let text = feed(&[
        "DTSTART;TZID=America/Los_Angeles:20250114T153000\r\nDTEND;TZID=America/Los_Angeles:20250114T163000\r\n\
         RRULE:FREQ=MONTHLY;BYDAY=2TU\r\nUID:board@google.com\r\nSUMMARY:Board Meeting",
        "DTSTART;TZID=America/Los_Angeles:20260130T140000\r\nRRULE:FREQ=MONTHLY;BYDAY=-1FR\r\nUID:pep@google.com\r\nSUMMARY:Pep Rally",
        "DTSTART;TZID=America/Los_Angeles:20260930T120000\r\nRRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=4\r\n\
         UID:report@google.com\r\nSUMMARY:Reports Due",
        "DTSTART;TZID=America/Los_Angeles:20260901T120000\r\nRRULE:FREQ=MONTHLY;BYMONTHDAY=1,15;UNTIL=20261201T000000Z\r\n\
         UID:lunch@google.com\r\nSUMMARY:Pizza Lunch",
    ]);
    let r = rows(&text, LA);
    assert_eq!(days(&r, "Board Meeting"), ["2026-10-13", "2026-11-10", "2026-12-08", "2027-01-12", "2027-02-09"]);
    assert!(r.iter().filter(|e| e.title == "Board Meeting").all(|e| e.start == "15:30" && e.end == "16:30"));
    assert_eq!(days(&r, "Pep Rally"), ["2026-10-30", "2026-11-27", "2026-12-25", "2027-01-29"]);
    assert_eq!(days(&r, "Reports Due"), ["2026-10-30", "2026-11-30", "2026-12-31"]);
    assert_eq!(days(&r, "Pizza Lunch"), ["2026-10-15", "2026-11-01", "2026-11-15"]);
}

#[test]
fn daily_series_drop_every_exdate_form() {
    let text = feed(&[
        "DTSTART;TZID=America/Los_Angeles:20261005T080000\r\nDTEND;TZID=America/Los_Angeles:20261005T083000\r\n\
         RRULE:FREQ=DAILY;COUNT=10\r\nEXDATE;TZID=America/Los_Angeles:20261007T080000,20261009T080000\r\n\
         EXDATE:20261012T150000Z\r\nEXDATE;VALUE=DATE:20261013\r\nUID:homeroom@google.com\r\nSUMMARY:Homeroom",
    ]);
    let r = rows(&text, LA);
    assert_eq!(days(&r, "Homeroom"), ["2026-10-05", "2026-10-06", "2026-10-08", "2026-10-10", "2026-10-11", "2026-10-14"]);
}

#[test]
fn moved_and_cancelled_instances_replace_their_occurrence() {
    let text = feed(&[
        "DTSTART;TZID=America/Los_Angeles:20260907T090000\r\nDTEND;TZID=America/Los_Angeles:20260907T094500\r\n\
         RRULE:FREQ=WEEKLY;BYDAY=MO;COUNT=10\r\nUID:adv@google.com\r\nSUMMARY:Advisory\r\nLOCATION:Room 12",
        "DTSTART;TZID=America/Los_Angeles:20261013T140000\r\nDTEND;TZID=America/Los_Angeles:20261013T144500\r\n\
         UID:adv@google.com\r\nRECURRENCE-ID;TZID=America/Los_Angeles:20261012T090000\r\nSUMMARY:Advisory\r\nLOCATION:Gym",
        "DTSTART;TZID=America/Los_Angeles:20261019T090000\r\nUID:adv@google.com\r\n\
         RECURRENCE-ID;TZID=America/Los_Angeles:20261019T090000\r\nSTATUS:CANCELLED\r\nSUMMARY:Advisory",
    ]);
    let r = rows(&text, LA);
    assert_eq!(days(&r, "Advisory"), ["2026-10-05", "2026-10-13", "2026-10-26", "2026-11-02", "2026-11-09"]);
    let moved = r.iter().find(|e| e.location == "Gym").unwrap();
    assert_eq!((moved.day.as_str(), moved.start.as_str(), moved.end.as_str()), ("2026-10-13", "14:00", "14:45"));
    // After the DST change the wall time holds.
    assert!(r.iter().any(|e| e.day == "2026-11-02" && e.start == "09:00"));

    // Ids: the series UID plus the original start, also for the moved one.
    let events = in_window(&text, LA);
    let moved = events.iter().find(|e| e.location == "Gym").unwrap();
    assert_eq!((moved.uid.as_str(), moved.key.as_str()), ("adv@google.com", "20261012T160000Z"));
    let again: Vec<(String, String)> = in_window(&text, LA).into_iter().map(|e| (e.uid, e.key)).collect();
    assert_eq!(again, events.iter().map(|e| (e.uid.clone(), e.key.clone())).collect::<Vec<_>>());
}

#[test]
fn cancelled_series_vanish_with_their_overrides() {
    let text = feed(&[
        "DTSTART;TZID=America/Los_Angeles:20261005T100000\r\nRRULE:FREQ=WEEKLY\r\nSTATUS:CANCELLED\r\nUID:gone@google.com\r\nSUMMARY:Club",
        "DTSTART;TZID=America/Los_Angeles:20261013T100000\r\nRECURRENCE-ID;TZID=America/Los_Angeles:20261012T100000\r\n\
         UID:gone@google.com\r\nSUMMARY:Club",
    ]);
    assert!(in_window(&text, LA).is_empty());
}

#[test]
fn multi_day_all_day_events_cover_every_day() {
    let text = feed(&[
        "DTSTART;VALUE=DATE:20261021\r\nDTEND;VALUE=DATE:20261024\r\nUID:break@google.com\r\nSUMMARY:Fall Break",
        "DTSTART;VALUE=DATE:20261001\r\nDTEND;VALUE=DATE:20261010\r\nUID:exams@google.com\r\nSUMMARY:Exam Window",
        "DTSTART;VALUE=DATE:20261102\r\nDURATION:P2D\r\nUID:conf@google.com\r\nSUMMARY:Conferences",
        "DTSTART;VALUE=DATE:20250101\r\nDTEND;VALUE=DATE:20270101\r\nUID:year@google.com\r\nSUMMARY:Too Long",
    ]);
    let r = rows(&text, LA);
    assert_eq!(days(&r, "Fall Break"), ["2026-10-21", "2026-10-22", "2026-10-23"]);
    assert!(r.iter().filter(|e| e.title == "Fall Break").all(|e| e.start.is_empty() && e.end.is_empty()));
    assert_eq!(days(&r, "Conferences"), ["2026-11-02", "2026-11-03"]);
    // Began before the window but runs into it.
    let exams = in_window(&text, LA).into_iter().find(|e| e.title == "Exam Window").unwrap();
    assert_eq!(exams.days(), Some((d(2026, 10, 1), d(2026, 10, 10))));
    // The span cap keeps a runaway event short (it then ends before the window).
    assert!(days(&r, "Too Long").is_empty());
}

#[test]
fn weekly_all_day_series_with_a_date_until() {
    let text = feed(&["DTSTART;VALUE=DATE:20261005\r\nDTEND;VALUE=DATE:20261006\r\nRRULE:FREQ=WEEKLY;UNTIL=20261019\r\nUID:spirit@google.com\r\nSUMMARY:Spirit Day"]);
    assert_eq!(days(&rows(&text, LA), "Spirit Day"), ["2026-10-05", "2026-10-12", "2026-10-19"]);
}

#[test]
fn rdates_and_durations() {
    let text = feed(&[
        "DTSTART;TZID=America/Los_Angeles:20261006T120000\r\nDURATION:PT1H30M\r\nRRULE:FREQ=WEEKLY;COUNT=2\r\n\
         RDATE;TZID=America/Los_Angeles:20261016T120000,20261023T120000\r\nUID:tutor@google.com\r\nSUMMARY:Tutoring",
    ]);
    let r = rows(&text, LA);
    assert_eq!(days(&r, "Tutoring"), ["2026-10-06", "2026-10-13", "2026-10-16", "2026-10-23"]);
    assert!(r.iter().all(|e| e.start == "12:00" && e.end == "13:30"));
}

#[test]
fn iana_windows_quoted_prefixed_and_unknown_zones() {
    let text = feed(&[
        "DTSTART;TZID=America/Los_Angeles:20261008T090000\r\nUID:a\r\nSUMMARY:IANA",
        "DTSTART;TZID=Pacific Standard Time:20261008T090000\r\nUID:b\r\nSUMMARY:Windows",
        "DTSTART;TZID=\"Pacific Standard Time\":20261008T090000\r\nUID:c\r\nSUMMARY:Quoted",
        "DTSTART;TZID=/mozilla.org/20050126_1/America/Los_Angeles:20261008T090000\r\nUID:d\r\nSUMMARY:Prefixed",
        "DTSTART;TZID=Nowhere/Unknown:20261008T090000\r\nUID:e\r\nSUMMARY:Unknown",
    ]);
    let r = rows(&text, JAKARTA);
    assert_eq!(r.len(), 5);
    // 09:00 PDT is 16:00 UTC is 23:00 in Jakarta.
    assert!(r.iter().all(|e| e.day == "2026-10-08" && e.start == "23:00"), "{r:?}");
}

#[test]
fn folded_long_summaries_with_escapes() {
    let text = feed(&[
        "DTSTART;VALUE=DATE:20261112\r\nUID:ptc@google.com\r\nSUMMARY:Parent-Teacher Conferences\\, Grades 9\\, 10\r\n  and 11 \\; bring your\r\n  schedule\\\r\n , please\r\nLOCATION:Main Hall\\, Building A",
    ]);
    let r = rows(&text, LA);
    assert_eq!(r[0].title, "Parent-Teacher Conferences, Grades 9, 10 and 11 ; bring your schedule, please");
    assert_eq!(r[0].location, "Main Hall, Building A");
}

#[test]
fn expansion_is_bounded() {
    let text = feed(&[
        "DTSTART:20190101T000000Z\r\nRRULE:FREQ=MINUTELY\r\nUID:spam1\r\nSUMMARY:Minutely",
        "DTSTART;TZID=America/Los_Angeles:20261001T000000\r\nRRULE:FREQ=HOURLY\r\nUID:spam2\r\nSUMMARY:Hourly",
        "DTSTART;TZID=America/Los_Angeles:20100104T070000\r\nRRULE:FREQ=DAILY\r\nUID:old\r\nSUMMARY:Daily since 2010",
    ]);
    let events = in_window(&text, LA);
    let count = |t: &str| events.iter().filter(|e| e.title == t).count();
    assert!(count("Minutely") <= crate::modules::integrations::ics::parse::expand::MAX_PER_SERIES);
    let hourly = count("Hourly");
    assert!(hourly > 1_000 && hourly <= crate::modules::integrations::ics::parse::expand::MAX_PER_SERIES, "{hourly}");
    // 2026-10-05 … 2027-02-10 inclusive.
    assert_eq!(count("Daily since 2010"), 129);
}

#[test]
fn file_imports_expand_every_frequency_to_the_last_plain_day() {
    let text = feed(&[
        "DTSTART;TZID=America/Los_Angeles:20260113T153000\r\nRRULE:FREQ=MONTHLY;BYDAY=2TU\r\nUID:m\r\nSUMMARY:Board",
        "DTSTART;VALUE=DATE:20260501\r\nUID:p\r\nSUMMARY:Last plain day",
    ]);
    let r = parse_ics(&text, LA);
    assert_eq!(days(&r, "Board"), ["2026-01-13", "2026-02-10", "2026-03-10", "2026-04-14"]);
}

#[test]
fn assignment_feeds_keep_single_day_all_day_events_on_their_day() {
    let text = feed(&[
        "DTSTART;VALUE=DATE:20261015\r\nDTEND;VALUE=DATE:20261016\r\nUID:a1@script\r\nSUMMARY:✓ Read chapter 4",
        "DTSTART;VALUE=DATE:20261016\r\nUID:a2@script\r\nSUMMARY:Lab report",
        "DTSTART;VALUE=DATE:20261017\r\nDTEND;VALUE=DATE:20261017\r\nUID:a3@script\r\nSUMMARY:No due date · Essay draft",
        "DTSTART:20261018\r\nDTEND:20261019\r\nUID:a4@script\r\nSUMMARY:Bare date",
        "DTSTART;VALUE=DATE:20261005\r\nUID:first@script\r\nSUMMARY:First day",
        "DTSTART;VALUE=DATE:20270210\r\nDTEND;VALUE=DATE:20270211\r\nUID:last@script\r\nSUMMARY:Last day",
        "DTSTART:20261015T155900Z\r\nDTEND:20261015T161400Z\r\nUID:t1@script\r\nSUMMARY:✓ Quiz",
    ]);
    // All-day days are calendar days: the same in every zone.
    for tz in [LA, JAKARTA, chrono_tz::Pacific::Auckland] {
        let r = rows(&text, tz);
        assert_eq!(days(&r, "✓ Read chapter 4"), ["2026-10-15"], "{tz}");
        assert_eq!(days(&r, "Lab report"), ["2026-10-16"], "{tz}");
        assert_eq!(days(&r, "No due date · Essay draft"), ["2026-10-17"], "{tz}");
        assert_eq!(days(&r, "Bare date"), ["2026-10-18"], "{tz}");
        assert_eq!(days(&r, "First day"), ["2026-10-05"], "{tz}");
        assert_eq!(days(&r, "Last day"), ["2027-02-10"], "{tz}");
        assert!(r.iter().filter(|e| e.title != "✓ Quiz").all(|e| e.start.is_empty() && e.end.is_empty()));
    }
    let quiz = |tz: Tz| rows(&text, tz).into_iter().find(|e| e.title == "✓ Quiz").unwrap();
    let la = quiz(LA);
    assert_eq!((la.day.as_str(), la.start.as_str(), la.end.as_str()), ("2026-10-15", "08:59", "09:14"));
    let bkk = quiz(JAKARTA);
    assert_eq!((bkk.day.as_str(), bkk.start.as_str(), bkk.end.as_str()), ("2026-10-15", "22:59", "23:14"));
    let one = in_window(&text, LA).into_iter().find(|e| e.uid == "a3@script").unwrap();
    assert_eq!(one.days(), Some((d(2026, 10, 17), d(2026, 10, 18))));
}

#[test]
fn a_fold_inside_a_multibyte_character_survives_decoding() {
    // "✓" is E2 9C 93; Google may fold between its bytes.
    let mut bytes = b"BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:x\r\nDTSTART;VALUE=DATE:20261015\r\nSUMMARY:\xE2\x9C".to_vec();
    bytes.extend_from_slice(b"\r\n \x93 Done\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n");
    let text = decode(&bytes);
    let r = parse_ics(&text, LA);
    assert_eq!(r[0].title, "✓ Done");
}
