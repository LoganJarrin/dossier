use chrono::{DateTime, Duration, Utc};
use chrono_tz::Tz;

use super::spec::{catch_up, decide, next_after, still_owed, CatchUp, Plan, ScheduleSpec};

const NY: Tz = chrono_tz::America::New_York;
const BKK: Tz = chrono_tz::Asia::Bangkok;

fn at(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

fn hm(h: u32, m: u32) -> u32 {
    h * 60 + m
}

fn next(spec: ScheduleSpec, tz: Tz, after: &str) -> DateTime<Utc> {
    let a = at(after);
    next_after(spec, tz, a, a)
}

#[test]
fn daily_keeps_local_time_across_new_york_dst() {
    let nine = ScheduleSpec::Daily { at: hm(9, 0) };
    // Sat Mar 7 2026, 10 AM EST → Sun Mar 8, 9 AM EDT (clocks sprang forward that night).
    assert_eq!(next(nine, NY, "2026-03-07T15:00:00Z"), at("2026-03-08T13:00:00Z"));
    // Sat Oct 31, 10 AM EDT → Sun Nov 1, 9 AM EST.
    assert_eq!(next(nine, NY, "2026-10-31T14:00:00Z"), at("2026-11-01T14:00:00Z"));
    // Earlier the same day.
    assert_eq!(next(nine, NY, "2026-11-01T12:00:00Z"), at("2026-11-01T14:00:00Z"));
}

#[test]
fn spring_forward_gap_shifts_by_the_gap() {
    // 2:30 AM does not exist on Mar 8 2026 in New York; it runs at 3:30 AM EDT.
    let spec = ScheduleSpec::Daily { at: hm(2, 30) };
    assert_eq!(next(spec, NY, "2026-03-08T05:00:00Z"), at("2026-03-08T07:30:00Z"));
    // And the next day is back to 2:30 AM EDT.
    assert_eq!(next(spec, NY, "2026-03-08T07:30:00Z"), at("2026-03-09T06:30:00Z"));
}

#[test]
fn fall_back_repeat_fires_once() {
    // 1:30 AM happens twice on Nov 1 2026; the first (EDT, 05:30Z) is used.
    let spec = ScheduleSpec::Daily { at: hm(1, 30) };
    let first = next(spec, NY, "2026-11-01T04:00:00Z");
    assert_eq!(first, at("2026-11-01T05:30:00Z"));
    // After it fires, the second 1:30 AM (EST, 06:30Z) is not a new occurrence.
    assert_eq!(next(spec, NY, "2026-11-01T05:30:00Z"), at("2026-11-02T06:30:00Z"));
}

#[test]
fn bangkok_has_no_dst() {
    let nine = ScheduleSpec::Daily { at: hm(9, 0) };
    assert_eq!(next(nine, BKK, "2026-03-07T03:00:00Z"), at("2026-03-08T02:00:00Z"));
    assert_eq!(next(nine, BKK, "2026-11-01T01:00:00Z"), at("2026-11-01T02:00:00Z"));
    // Late evening UTC is already the next morning in Bangkok.
    assert_eq!(next(ScheduleSpec::Daily { at: hm(6, 15) }, BKK, "2026-11-28T22:00:00Z"), at("2026-11-28T23:15:00Z"));
}

#[test]
fn weekdays_skip_the_weekend() {
    let spec = ScheduleSpec::Weekdays { at: hm(8, 0) };
    // Fri Mar 6 2026, 9 AM EST → Mon Mar 9, 8 AM EDT.
    assert_eq!(next(spec, NY, "2026-03-06T14:00:00Z"), at("2026-03-09T12:00:00Z"));
    assert_eq!(next(spec, BKK, "2026-03-06T02:00:00Z"), at("2026-03-09T01:00:00Z"));
}

#[test]
fn mondays_wait_a_week() {
    let spec = ScheduleSpec::Mondays { at: hm(17, 0) };
    // Mon Mar 2 2026, 6 PM EST → Mon Mar 9, 5 PM EDT.
    assert_eq!(next(spec, NY, "2026-03-02T23:00:00Z"), at("2026-03-09T21:00:00Z"));
    // Before it on the Monday itself.
    assert_eq!(next(spec, NY, "2026-03-09T12:00:00Z"), at("2026-03-09T21:00:00Z"));
}

#[test]
fn every_hours_counts_elapsed_time_from_the_anchor() {
    let spec = ScheduleSpec::EveryHours { hours: 6 };
    let anchor = at("2026-03-08T04:00:00Z");
    // Across the New York spring-forward, still six real hours apart.
    assert_eq!(next_after(spec, NY, anchor, anchor), at("2026-03-08T10:00:00Z"));
    assert_eq!(next_after(spec, NY, at("2026-03-08T11:00:00Z"), anchor), at("2026-03-08T16:00:00Z"));
    // A clock that went backwards still waits a full interval.
    assert_eq!(next_after(spec, BKK, at("2026-03-08T01:00:00Z"), anchor), at("2026-03-08T10:00:00Z"));
}

#[test]
fn missed_run_rule() {
    let nine = ScheduleSpec::Daily { at: hm(9, 0) };
    let due = at("2026-11-28T14:00:00Z");
    assert_eq!(catch_up(nine, NY, due, at("2026-11-28T13:59:00Z")), CatchUp::NotYet);
    // Missed by 11 hours: fires once.
    assert_eq!(
        catch_up(nine, NY, due, at("2026-11-29T01:00:00Z")),
        CatchUp::Fire { due, next: at("2026-11-29T14:00:00Z") }
    );
    // Exactly 12 hours: skipped.
    assert_eq!(
        catch_up(nine, NY, due, at("2026-11-29T02:00:00Z")),
        CatchUp::Skip { due, next: at("2026-11-29T14:00:00Z") }
    );
    // Closed for three days: one run for the latest occurrence, if recent.
    assert_eq!(
        catch_up(nine, NY, due, at("2026-12-01T15:00:00Z")),
        CatchUp::Fire { due: at("2026-12-01T14:00:00Z"), next: at("2026-12-02T14:00:00Z") }
    );
}

#[test]
fn missed_every_hours_fires_for_the_latest_slot() {
    let spec = ScheduleSpec::EveryHours { hours: 2 };
    let due = at("2026-11-28T00:00:00Z");
    // Asleep for 25 hours: the 00:00Z slot is recent, so one run, then 02:00Z.
    assert_eq!(
        catch_up(spec, BKK, due, at("2026-11-29T01:00:00Z")),
        CatchUp::Fire { due: at("2026-11-29T00:00:00Z"), next: at("2026-11-29T02:00:00Z") }
    );
}

#[test]
fn deferred_delivery_is_owed_for_twelve_hours() {
    let due = at("2026-11-28T14:00:00Z");
    assert!(still_owed(due, due + Duration::hours(11)));
    assert!(!still_owed(due, due + Duration::hours(12)));
}

#[test]
fn spec_validation() {
    assert!(ScheduleSpec::Daily { at: 0 }.validate().is_ok());
    assert!(ScheduleSpec::Weekdays { at: 23 * 60 + 59 }.validate().is_ok());
    assert_eq!(ScheduleSpec::Mondays { at: 24 * 60 }.validate().unwrap_err().code(), "invalid");
    assert!(ScheduleSpec::EveryHours { hours: 1 }.validate().is_ok());
    assert!(ScheduleSpec::EveryHours { hours: 24 }.validate().is_ok());
    assert!(ScheduleSpec::EveryHours { hours: 0 }.validate().is_err());
    assert!(ScheduleSpec::EveryHours { hours: 25 }.validate().is_err());
}

#[test]
fn spec_json_shape() {
    let s: ScheduleSpec = serde_json::from_str(r#"{"kind":"every_hours","hours":4}"#).unwrap();
    assert_eq!(s, ScheduleSpec::EveryHours { hours: 4 });
    assert_eq!(serde_json::to_string(&ScheduleSpec::Weekdays { at: 540 }).unwrap(), r#"{"kind":"weekdays","at":540}"#);
}

#[test]
fn a_pass_delivers_at_most_once() {
    let spec = ScheduleSpec::EveryHours { hours: 2 };
    let now = at("2026-11-28T12:30:00Z");
    // Deferred at 10:00, retry due 10:15, and the 12:00 slot due too: one run, for 12:00.
    let owed = Some((at("2026-11-28T10:00:00Z"), at("2026-11-28T10:15:00Z")));
    assert_eq!(
        decide(spec, BKK, Some(at("2026-11-28T12:00:00Z")), owed, now),
        Plan::Fire { due: at("2026-11-28T12:00:00Z"), next: at("2026-11-28T14:00:00Z") }
    );
    // Nothing scheduled yet: the owed run is retried.
    assert_eq!(decide(spec, BKK, Some(at("2026-11-28T14:00:00Z")), owed, now), Plan::Retry { due: at("2026-11-28T10:00:00Z") });
    // Not time to retry yet.
    let later = Some((at("2026-11-28T10:00:00Z"), at("2026-11-28T12:45:00Z")));
    assert_eq!(decide(spec, BKK, Some(at("2026-11-28T14:00:00Z")), later, now), Plan::Wait { next: None });
    // Owed for 12 hours: given up.
    assert_eq!(
        decide(spec, BKK, Some(at("2026-11-28T23:00:00Z")), owed, at("2026-11-28T22:00:00Z")),
        Plan::GiveUp { due: at("2026-11-28T10:00:00Z") }
    );
}

#[test]
fn a_pass_fixes_missing_or_stale_due_times() {
    let nine = ScheduleSpec::Daily { at: 9 * 60 };
    let now = at("2026-11-28T12:00:00Z");
    assert_eq!(decide(nine, NY, None, None, now), Plan::Wait { next: Some(at("2026-11-28T14:00:00Z")) });
    assert_eq!(decide(nine, NY, Some(at("2026-11-28T14:00:00Z")), None, now), Plan::Wait { next: None });
    // Computed in Bangkok (9 AM there is 02:00Z), now the Mac is in New York.
    assert_eq!(decide(nine, NY, Some(at("2026-11-29T02:00:00Z")), None, now), Plan::Wait { next: Some(at("2026-11-28T14:00:00Z")) });
}
