use super::*;

const JAKARTA: Tz = chrono_tz::Asia::Jakarta;

fn wrap(events: &[&str]) -> String {
    let body: Vec<String> = events.iter().map(|e| format!("BEGIN:VEVENT\r\n{e}\r\nEND:VEVENT")).collect();
    format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{}\r\nEND:VCALENDAR\r\n", body.join("\r\n"))
}

#[test]
fn utc_times_convert_to_the_chosen_zone() {
    let text = wrap(&["DTSTART:20261006T004500Z\r\nDTEND:20261006T020500Z\r\nSUMMARY:English 11 (1)\r\nLOCATION:B-30"]);
    let rows = parse_ics(&text, JAKARTA);
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].day.as_str(), rows[0].start.as_str(), rows[0].end.as_str()), ("2026-10-06", "07:45", "09:05"));
    let la = parse_ics(&text, chrono_tz::America::Los_Angeles);
    assert_eq!((la[0].day.as_str(), la[0].start.as_str()), ("2026-10-05", "17:45"));
}

#[test]
fn tzid_and_floating_times() {
    let text = wrap(&[
        "DTSTART;TZID=Asia/Jakarta:20261006T074500\r\nDTEND;TZID=Asia/Jakarta:20261006T090500\r\nSUMMARY:A",
        "DTSTART:20261007T100000\r\nSUMMARY:Floating",
    ]);
    let rows = parse_ics(&text, chrono_tz::UTC);
    assert_eq!((rows[0].start.as_str(), rows[0].end.as_str()), ("00:45", "02:05"));
    assert_eq!((rows[1].start.as_str(), rows[1].end.as_str()), ("10:00", "10:00"));
}

#[test]
fn folding_escapes_all_day_and_cancelled() {
    let text = wrap(&[
        "DTSTART;VALUE=DATE:20261009\r\nSUMMARY:Math\r\n  Summative\\, unit 2\r\nLOCATION:Room\\; 4",
        "DTSTART:20261008T010000Z\r\nSTATUS:CANCELLED\r\nSUMMARY:Gone",
        "DTSTART;VALUE=DATE:20261010",
    ]);
    let rows = parse_ics(&text, JAKARTA);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Math Summative, unit 2");
    assert_eq!(rows[0].location, "Room; 4");
    assert_eq!((rows[0].start.as_str(), rows[0].end.as_str()), ("", ""));
    assert_eq!(rows[1].title, "(no title)");
}

#[test]
fn weekly_rules_expand_to_the_last_dated_event() {
    let text = wrap(&[
        "UID:w1\r\nDTSTART;TZID=Asia/Jakarta:20260907T090500\r\nDTEND;TZID=Asia/Jakarta:20260907T093500\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE\r\nEXDATE;TZID=Asia/Jakarta:20260909T090500\r\nSUMMARY:Help (11)",
        "DTSTART;VALUE=DATE:20260921\r\nSUMMARY:Last plain event",
    ]);
    let rows = parse_ics(&text, JAKARTA);
    let tutorials: Vec<&str> = rows.iter().filter(|r| r.title.starts_with("Help")).map(|r| r.day.as_str()).collect();
    assert_eq!(tutorials, ["2026-09-07", "2026-09-14", "2026-09-16", "2026-09-21"]);
}

#[test]
fn until_count_interval_and_overrides() {
    let text = wrap(&[
        "UID:a\r\nDTSTART:20260901T010000Z\r\nRRULE:FREQ=WEEKLY;UNTIL=20260914T000000Z\r\nSUMMARY:Until",
        "UID:b\r\nDTSTART:20260901T010000Z\r\nRRULE:FREQ=WEEKLY;COUNT=2\r\nSUMMARY:Count",
        "UID:c\r\nDTSTART:20260901T010000Z\r\nRRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=TU\r\nSUMMARY:Every other",
        "UID:c\r\nRECURRENCE-ID:20260915T010000Z\r\nDTSTART:20260915T030000Z\r\nSUMMARY:Every other (moved)",
        "DTSTART;VALUE=DATE:20261001\r\nSUMMARY:End",
    ]);
    let rows = parse_ics(&text, JAKARTA);
    let days = |t: &str| -> Vec<String> { rows.iter().filter(|r| r.title == t).map(|r| r.day.clone()).collect() };
    assert_eq!(days("Until"), ["2026-09-01", "2026-09-08"]);
    assert_eq!(days("Count"), ["2026-09-01", "2026-09-08"]);
    assert_eq!(days("Every other"), ["2026-09-01", "2026-09-29"]);
    assert_eq!(days("Every other (moved)"), ["2026-09-15"]);
}

#[test]
fn feeds_expand_weekly_rules_to_the_window_end() {
    // Only a recurring class: a file import stops at its first day, a feed runs on.
    let text = wrap(&["UID:c1\r\nDTSTART:20261006T004500Z\r\nDTEND:20261006T020500Z\r\nRRULE:FREQ=WEEKLY;BYDAY=TU\r\nSUMMARY:English 11 (1)"]);
    assert_eq!(parse_ics(&text, JAKARTA).len(), 1);
    let (from, to) = (NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(), NaiveDate::from_ymd_opt(2026, 10, 27).unwrap());
    let rows: Vec<CalEvent> = parse_events(&text, JAKARTA, from, to).iter().flat_map(|e| to_cal_events(e, JAKARTA)).collect();
    let days: Vec<&str> = rows.iter().map(|r| r.day.as_str()).collect();
    assert_eq!(days, ["2026-10-06", "2026-10-13", "2026-10-20", "2026-10-27"]);
    assert_eq!((rows[0].start.as_str(), rows[0].end.as_str()), ("07:45", "09:05"));
}
