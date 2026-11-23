//! The lexer, zone lookup and value parsers on their own.

use super::lines::{parse, parse_line, unfold};
use super::values::{parse_duration, Stamp};
use super::zones::{lookup, Zones};
use super::*;

#[test]
fn quoted_parameters_keep_their_colons() {
    let p = parse_line("DTSTART;TZID=\"(UTC-08:00) Pacific; US\";VALUE=DATE-TIME:20261008T090000").unwrap();
    assert_eq!(p.name, "DTSTART");
    assert_eq!(p.param("TZID"), Some("(UTC-08:00) Pacific; US"));
    assert_eq!(p.param("VALUE"), Some("DATE-TIME"));
    assert_eq!(p.value, "20261008T090000");
    assert_eq!(parse_line("summary:lower").unwrap().name, "SUMMARY");
    assert!(parse_line("no delimiter").is_none());
}

#[test]
fn unfolding_and_nested_components() {
    assert_eq!(unfold("A:1\r\n 2\r\n\t3\nB:4\r\n\r\n"), ["A:123", "B:4"]);
    let root = parse("BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:e\nBEGIN:VALARM\nTRIGGER:-PT10M\nEND:VALARM\nEND:VEVENT\nEND:VCALENDAR");
    let mut events = Vec::new();
    root.find_all("VEVENT", &mut events);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].value("UID"), "e");
    assert!(events[0].prop("TRIGGER").is_none());
    // An unterminated feed still yields its events.
    let unterminated = parse("BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:x");
    let mut open = Vec::new();
    unterminated.find_all("VEVENT", &mut open);
    assert_eq!(open.len(), 1);
}

#[test]
fn zone_names_resolve() {
    assert_eq!(lookup("America/Los_Angeles"), Some(chrono_tz::America::Los_Angeles));
    assert_eq!(lookup("\"Pacific Standard Time\""), Some(chrono_tz::America::Los_Angeles));
    assert_eq!(lookup("W. Europe Standard Time"), Some(chrono_tz::Europe::Berlin));
    assert_eq!(lookup("/citadel.org/20190914_1/Asia/Bangkok"), Some(chrono_tz::Asia::Bangkok));
    assert_eq!(lookup("UTC"), Some(chrono_tz::UTC));
    assert_eq!(lookup("Mars/Olympus"), None);

    let feed = "BEGIN:VCALENDAR\nX-WR-TIMEZONE:Asia/Tokyo\nBEGIN:VTIMEZONE\nTZID:School Time\nX-LIC-LOCATION:Europe/Paris\nEND:VTIMEZONE\n\
                BEGIN:VTIMEZONE\nTZID:Fixed Seven\nBEGIN:STANDARD\nTZOFFSETTO:+0700\nEND:STANDARD\nEND:VTIMEZONE\nEND:VCALENDAR";
    let zones = Zones::new(&parse(feed), chrono_tz::UTC);
    assert_eq!(zones.resolve("School Time"), chrono_tz::Europe::Paris);
    assert_eq!(zones.resolve("Fixed Seven").name(), "Etc/GMT-7");
    assert_eq!(zones.resolve("Who Knows"), chrono_tz::Asia::Tokyo);
    let bare = Zones::new(&parse("BEGIN:VCALENDAR\nEND:VCALENDAR"), chrono_tz::Asia::Bangkok);
    assert_eq!(bare.resolve("Who Knows"), chrono_tz::Asia::Bangkok);
}

#[test]
fn durations_and_keys() {
    assert_eq!(parse_duration("PT1H30M"), Some(Duration::minutes(90)));
    assert_eq!(parse_duration("P1W"), Some(Duration::days(7)));
    assert_eq!(parse_duration("P2DT3H"), Some(Duration::hours(51)));
    assert_eq!(parse_duration("-PT15M"), Some(Duration::zero()));
    assert_eq!(parse_duration("P"), None);
    assert_eq!(parse_duration("PT5"), None);
    let day = NaiveDate::from_ymd_opt(2026, 10, 15).unwrap();
    assert_eq!(Stamp::Date(day).key(), "20261015");
    let la = Stamp::Zoned(day.and_hms_opt(9, 0, 0).unwrap(), chrono_tz::America::Los_Angeles);
    assert_eq!(la.key(), "20261015T160000Z");
}
