//! Unit tests for `calendars/store.rs`.

use super::*;
use crate::core::db::Db;
use crate::modules::integrations::calendars::{subscriptions, CALCOM_ACCOUNT, CALCOM_CALENDAR_ID};
use crate::modules::integrations::accounts::store::{update_account, upsert_account, AccountPatch};

fn db() -> Db {
    crate::modules::test_db()
}

fn ev(id: &str, cal: &str, start: &str, end: &str) -> EventRow {
    EventRow {
        source: Source::Google,
        account: "a@x.com".into(),
        calendar_id: cal.into(),
        event_id: id.into(),
        title: id.into(),
        start_at: start.into(),
        end_at: end.into(),
        all_day: false,
        start_day: None,
        end_day: None,
        location: None,
        meet_link: None,
        attendees: 0,
        status: "confirmed".into(),
        html_link: None,
        event_type: None,
        updated: None,
    }
}

const WINDOW: (&str, &str) = ("2026-10-01T00:00:00Z", "2026-11-01T00:00:00Z");
const DAY: (&str, &str) = ("2026-10-06T00:00:00Z", "2026-10-07T00:00:00Z");

fn meta(id: &str, name: &str, selected: bool) -> CalendarMeta {
    CalendarMeta { id: id.into(), name: name.into(), color: None, primary: false, selected }
}

#[test]
fn events_respect_calendar_visibility() {
    db().with(|c| {
        upsert_account(c, "a@x.com", "#111111")?;
        let cals = vec![
            CalendarMeta { id: "p".into(), name: "Main".into(), color: Some("#222222".into()), primary: true, selected: true },
            meta("h", "Hidden", false),
        ];
        assert!(upsert_google_changed(c, "a@x.com", &cals)?);
        assert_eq!(replace_events_diff(c, Source::Google, "a@x.com", "p", WINDOW, &[ev("e1", "p", "2026-10-06T10:00:00Z", "2026-10-06T11:00:00Z")])?, Some(true));
        assert_eq!(replace_events_diff(c, Source::Google, "a@x.com", "h", WINDOW, &[ev("e2", "h", "2026-10-06T10:00:00Z", "2026-10-06T11:00:00Z")])?, Some(true));
        let got = visible_events(c, DAY.0, DAY.1)?;
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].color, "#222222");
        assert_eq!(got[0].calendar_name, "Main");
        update_calendar(c, "a@x.com", "h", Some(true), None)?;
        assert_eq!(visible_events(c, DAY.0, DAY.1)?.len(), 2);
        // A calendar that disappears from Google takes its events with it.
        assert!(upsert_google_changed(c, "a@x.com", &cals[..1])?);
        assert_eq!(list_calendars(c)?.len(), 1);
        assert_eq!(visible_events(c, DAY.0, DAY.1)?.len(), 1);
        Ok(())
    })
    .unwrap();
}

#[test]
fn cancelled_events_and_disabled_accounts_are_not_visible() {
    db().with(|c| {
        upsert_account(c, "a@x.com", "#111111")?;
        assert!(upsert_google_changed(c, "a@x.com", &[meta("p", "Main", true)])?);
        let cancelled = EventRow { status: "cancelled".into(), ..ev("gone", "p", "2026-10-06T12:00:00Z", "2026-10-06T13:00:00Z") };
        assert_eq!(replace_events_diff(c, Source::Google, "a@x.com", "p", WINDOW, &[ev("e1", "p", "2026-10-06T10:00:00Z", "2026-10-06T11:00:00Z"), cancelled])?, Some(true));
        let got = visible_events(c, DAY.0, DAY.1)?;
        assert_eq!(got.iter().map(|e| e.row.event_id.as_str()).collect::<Vec<_>>(), vec!["e1"]);
        assert_eq!(got[0].row.key(), "google:a@x.com:p:e1");
        update_account(c, "a@x.com", &AccountPatch { color: None, calendar_enabled: Some(false), mail_enabled: None, mail_ai_enabled: None })?;
        assert!(visible_events(c, DAY.0, DAY.1)?.is_empty());
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_sync_for_a_removed_account_or_calendar_writes_nothing() {
    db().with(|c| {
        let row = [ev("e1", "p", "2026-10-06T10:00:00Z", "2026-10-06T11:00:00Z")];
        assert_eq!(replace_events_diff(c, Source::Google, "a@x.com", "p", WINDOW, &row)?, None, "unknown account");
        upsert_account(c, "a@x.com", "#111111")?;
        assert_eq!(replace_events_diff(c, Source::Google, "a@x.com", "p", WINDOW, &row)?, None, "calendar not listed");
        assert!(upsert_google_changed(c, "a@x.com", &[meta("p", "Main", true)])?);
        update_account(c, "a@x.com", &AccountPatch { color: None, calendar_enabled: Some(false), mail_enabled: None, mail_ai_enabled: None })?;
        assert_eq!(replace_events_diff(c, Source::Google, "a@x.com", "p", WINDOW, &row)?, None, "calendars turned off");
        assert_eq!(replace_events_diff(c, Source::Ics, ICS_ACCOUNT, "s1", WINDOW, &row)?, None, "no such subscription");
        let n: i64 = c.query_row("SELECT COUNT(*) FROM integrations_events", [], |r| r.get(0))?;
        assert_eq!(n, 0);
        Ok(())
    })
    .unwrap();
}

#[test]
fn calendar_events_ignore_visibility_and_read_all_day_by_local_day() {
    db().with(|c| {
        upsert_account(c, "a@x.com", "#111111")?;
        let cals = vec![meta("s", "School", false)];
        assert!(upsert_google_changed(c, "a@x.com", &cals)?);
        let mut all_day = ev("hol", "s", "2026-10-08T17:00:00Z", "2026-10-09T17:00:00Z");
        all_day.all_day = true;
        all_day.start_day = Some("2026-10-09".into());
        all_day.end_day = Some("2026-10-10".into());
        let rows = [ev("p1", "s", "2026-10-06T00:45:00Z", "2026-10-06T02:05:00Z"), all_day];
        assert_eq!(calendar_sync(c, "a@x.com", "s")?.unwrap().synced_to, None);
        assert_eq!(replace_events_diff(c, Source::Google, "a@x.com", "s", ("2026-10-01T00:00:00Z", "2027-02-01T00:00:00Z"), &rows)?, Some(true));
        let got = calendar_events(c, "a@x.com", "s", ("2026-10-05T17:00:00Z", "2026-10-06T17:00:00Z"), ("2026-10-06", "2026-10-06"))?;
        assert_eq!(got.iter().map(|e| e.event_id.as_str()).collect::<Vec<_>>(), vec!["p1"]);
        let got = calendar_events(c, "a@x.com", "s", ("2026-10-08T17:00:00Z", "2026-10-09T17:00:00Z"), ("2026-10-09", "2026-10-09"))?;
        assert_eq!(got.iter().map(|e| e.event_id.as_str()).collect::<Vec<_>>(), vec!["hol"]);
        let info = calendar_sync(c, "a@x.com", "s")?.unwrap();
        assert_eq!((info.name.as_str(), info.synced_to.as_deref()), ("School", Some("2027-02-01T00:00:00Z")), "a replace records its window");
        // A re-sync of the calendar list keeps the recorded window.
        assert!(!upsert_google_changed(c, "a@x.com", &cals)?);
        assert!(calendar_sync(c, "a@x.com", "s")?.unwrap().synced_at.is_some());
        Ok(())
    })
    .unwrap();
}

#[test]
fn subscriptions_behave_like_calendars() {
    db().with(|c| {
        subscriptions::insert(c, "s1", "Timetable", "calendar.google.com", "#22d3ee")?;
        let row = EventRow {
            source: Source::Ics,
            account: ICS_ACCOUNT.into(),
            calendar_id: "s1".into(),
            location: Some("3-205".into()),
            ..ev("english", "s1", "2026-10-06T00:45:00Z", "2026-10-06T02:05:00Z")
        };
        assert_eq!(replace_events_diff(c, Source::Ics, ICS_ACCOUNT, "s1", ("2026-10-01T00:00:00Z", "2027-02-01T00:00:00Z"), &[row])?, Some(true));

        // Listed with Google calendars, under the pseudo-account.
        let cals = list_calendars(c)?;
        assert_eq!((cals[0].account.as_str(), cals[0].calendar_id.as_str()), (ICS_ACCOUNT, "s1"));
        // Shown in the calendar view with its own name and colour.
        let got = visible_events(c, DAY.0, DAY.1)?;
        assert_eq!((got[0].calendar_name.as_str(), got[0].color.as_str()), ("Timetable", "#22d3ee"));
        update_calendar(c, ICS_ACCOUNT, "s1", Some(false), None)?;
        assert!(visible_events(c, DAY.0, DAY.1)?.is_empty());
        // Readable by Study regardless of visibility.
        let sync = calendar_sync(c, ICS_ACCOUNT, "s1")?.unwrap();
        assert_eq!(sync.synced_to.as_deref(), Some("2027-02-01T00:00:00Z"));
        let rows = calendar_events(c, ICS_ACCOUNT, "s1", ("2026-10-05T17:00:00Z", "2026-10-06T17:00:00Z"), ("2026-10-06", "2026-10-06"))?;
        assert_eq!(rows.len(), 1);

        let one = subscriptions::get(c, "s1")?.unwrap();
        assert_eq!((one.event_count, one.host.as_str()), (1, "calendar.google.com"));
        subscriptions::record_failure(c, "s1", "  Timed out ")?;
        assert_eq!(subscriptions::get(c, "s1")?.unwrap().last_error.as_deref(), Some("Timed out"));
        assert!(subscriptions::clear_error_changed(c, "s1")?);
        assert_eq!(subscriptions::get(c, "s1")?.unwrap().last_error, None);
        assert_eq!(subscriptions::rename(c, "s1", "School")?, 1);

        subscriptions::delete(c, "s1")?;
        assert!(subscriptions::list(c)?.is_empty());
        assert!(calendar_sync(c, ICS_ACCOUNT, "s1")?.is_none());
        let left: i64 = c.query_row("SELECT COUNT(*) FROM integrations_events", [], |r| r.get(0))?;
        assert_eq!(left, 0);
        Ok(())
    })
    .unwrap();
}

#[test]
fn calcom_bookings_need_no_calendar_row_and_take_the_fixed_name() {
    db().with(|c| {
        let row = EventRow {
            source: Source::Calcom,
            account: CALCOM_ACCOUNT.into(),
            calendar_id: CALCOM_CALENDAR_ID.into(),
            ..ev("b1", "calcom", "2026-10-06T10:00:00Z", "2026-10-06T11:00:00Z")
        };
        assert_eq!(replace_events_diff(c, Source::Calcom, CALCOM_ACCOUNT, CALCOM_CALENDAR_ID, WINDOW, &[row])?, Some(true));
        let got = visible_events(c, DAY.0, DAY.1)?;
        assert_eq!((got[0].calendar_name.as_str(), got[0].color.as_str()), (CALCOM_NAME, CALCOM_COLOR));
        assert!(connected(c)?, "synced bookings count as a connected calendar");
        assert_eq!(clear_source_events(c, Source::Calcom)?, 1);
        assert!(visible_events(c, DAY.0, DAY.1)?.is_empty());
        assert!(!connected(c)?);
        Ok(())
    })
    .unwrap();
}

#[test]
fn connected_needs_a_google_calendar_or_a_subscription() {
    db().with(|c| {
        assert!(!connected(c)?);
        subscriptions::insert(c, "s1", "School", "example.com", "#fff")?;
        assert!(connected(c)?);
        Ok(())
    })
    .unwrap();
}

#[test]
fn events_differ_only_on_content_in_the_window() {
    let a = ev("a", "p", "2026-10-06T10:00:00Z", "2026-10-06T11:00:00Z");
    let b = ev("b", "p", "2026-10-07T10:00:00Z", "2026-10-07T11:00:00Z");
    assert!(!events_differ(vec![b.clone(), a.clone()], &[a.clone(), b.clone()], WINDOW), "order does not matter");
    assert!(events_differ(vec![a.clone()], &[a.clone(), b.clone()], WINDOW), "added");
    assert!(events_differ(vec![a.clone(), b.clone()], &[a.clone()], WINDOW), "removed");
    let renamed = EventRow { title: "Renamed".into(), ..a.clone() };
    assert!(events_differ(vec![a.clone()], &[renamed.clone()], WINDOW), "edited");
    assert!(!events_differ(vec![renamed.clone()], &[a.clone(), renamed], WINDOW), "the last copy of an id wins");
    let outside = ev("x", "p", "2026-12-01T10:00:00Z", "2026-12-01T11:00:00Z");
    assert!(!events_differ(vec![a.clone()], &[a, outside], WINDOW), "rows outside the window are not read back");
}

#[test]
fn a_repeated_sync_reports_no_change() {
    db().with(|c| {
        upsert_account(c, "a@x.com", "#111111")?;
        assert!(upsert_google_changed(c, "a@x.com", &[meta("p", "Main", true)])?, "new calendar");
        assert!(!upsert_google_changed(c, "a@x.com", &[meta("p", "Main", true)])?, "same calendar");
        assert!(upsert_google_changed(c, "a@x.com", &[meta("p", "Renamed", true)])?, "renamed");
        let rows = [ev("e1", "p", "2026-10-06T10:00:00Z", "2026-10-06T11:00:00Z")];
        assert_eq!(replace_events_diff(c, Source::Google, "a@x.com", "p", WINDOW, &rows)?, Some(true));
        assert_eq!(replace_events_diff(c, Source::Google, "a@x.com", "p", WINDOW, &rows)?, Some(false));
        assert_eq!(replace_events_diff(c, Source::Google, "a@x.com", "p", WINDOW, &[])?, Some(true));
        assert_eq!(replace_events_diff(c, Source::Google, "a@x.com", "gone", WINDOW, &rows)?, None);
        assert!(upsert_google_changed(c, "a@x.com", &[])?, "removed");
        Ok(())
    })
    .unwrap();
}
