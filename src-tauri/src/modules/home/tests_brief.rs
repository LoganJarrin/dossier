//! Brief assembly against an in-memory database: empty, partial and full.

use chrono::{DateTime, Duration, NaiveDate, Utc};
use rusqlite::{params, Connection};
use serde_json::json;

use super::brief::{assemble, greeting, Brief, BriefInput, SectionStatus};
use crate::modules::agents::testkit;
use crate::modules::test_db;
use crate::core::error::AppResult;
use crate::core::time::{fmt_utc, local_midnight_utc};

const TODAY: &str = "2026-10-07";

fn today() -> NaiveDate {
    NaiveDate::parse_from_str(TODAY, "%Y-%m-%d").unwrap()
}

fn input() -> BriefInput {
    BriefInput { today: today(), hour: 8 }
}

/// Local midnight of today plus `hours`, as RFC 3339 UTC.
fn at(hours: i64) -> String {
    let midnight: DateTime<Utc> = DateTime::parse_from_rfc3339(&local_midnight_utc(today())).unwrap().into();
    fmt_utc(midnight + Duration::hours(hours))
}

fn run(f: impl FnOnce(&mut Connection) -> AppResult<()>) {
    test_db().with(f).unwrap();
}

fn google_account(c: &Connection) -> AppResult<()> {
    c.execute("INSERT INTO integrations_google_accounts(email) VALUES ('me@x.com')", [])?;
    c.execute(
        "INSERT INTO integrations_calendars(account, calendar_id, name, visible) VALUES ('me@x.com', 'p', 'Main', 1)",
        [],
    )?;
    Ok(())
}

fn event(c: &Connection, id: &str, title: &str, start: &str, end: &str, all_day: Option<(&str, &str)>) -> AppResult<()> {
    c.execute(
        "INSERT INTO integrations_events(source, account, calendar_id, event_id, title, start_at, end_at, all_day, start_day, end_day)
         VALUES ('google', 'me@x.com', 'p', ?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![id, title, start, end, all_day.is_some(), all_day.map(|d| d.0), all_day.map(|d| d.1)],
    )?;
    Ok(())
}

fn data<T: Clone>(s: &Option<super::brief::Section<T>>) -> T {
    s.as_ref().and_then(|s| s.data.clone()).expect("section has data")
}

fn status<T>(s: &Option<super::brief::Section<T>>) -> SectionStatus {
    s.as_ref().expect("section is visible").status
}

#[test]
fn greeting_follows_the_hour() {
    assert_eq!(greeting(3), "Working late");
    assert_eq!(greeting(8), "Good morning");
    assert_eq!(greeting(13), "Good afternoon");
    assert_eq!(greeting(21), "Good evening");
}

#[test]
fn empty_state_degrades_to_hints() {
    run(|c| {
        let b: Brief = assemble(c, &input())?;
        assert_eq!(b.day, TODAY);
        assert_eq!(b.greeting, "Good morning");
        assert_eq!(b.order, vec!["calendar", "study", "training", "agents", "mail", "news"]);
        assert!(!b.focus_enabled);
        for (s, hint) in [
            (status(&b.calendar), &b.calendar.as_ref().unwrap().hint),
            (status(&b.training), &b.training.as_ref().unwrap().hint),
            (status(&b.agents), &b.agents.as_ref().unwrap().hint),
            (status(&b.mail), &b.mail.as_ref().unwrap().hint),
        ] {
            assert_eq!(s, SectionStatus::Setup);
            assert!(hint.as_deref().unwrap_or_default().contains("Settings"));
        }
        let news = b.news.as_ref().unwrap();
        assert_eq!(news.status, SectionStatus::Ready);
        assert!(news.data.is_none() && news.hint.is_some());
        assert_ne!(status(&b.study), SectionStatus::Setup, "study needs no setup");
        assert!(!b.summary.is_empty());
        Ok(())
    });
}

#[test]
fn partial_sources_and_hidden_sections() {
    run(|c| {
        google_account(c)?;
        event(c, "e1", "Standup", &at(9), &at(10), None)?;
        event(c, "e2", "Yesterday", &at(-20), &at(-19), None)?;
        event(c, "e3", "Holiday", &at(0), &at(24), Some((TODAY, "2026-10-08")))?;
        testkit::repo(c, "dossier", None)?;
        c.execute(
            "INSERT INTO settings(key, value) VALUES ('home.brief', ?1)",
            [json!({"sections": [{"id": "agents", "enabled": true}, {"id": "news", "enabled": false}]}).to_string()],
        )?;
        let b = assemble(c, &input())?;
        assert_eq!(b.order, vec!["agents", "calendar", "study", "training", "mail"]);
        assert!(b.news.is_none(), "hidden sections are left out entirely");

        let cal = data(&b.calendar);
        assert_eq!(cal.events.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), vec!["Standup"]);
        assert_eq!(cal.all_day.len(), 1);
        assert_eq!(cal.all_day[0].title, "Holiday");

        let agents = data(&b.agents);
        assert_eq!((agents.needs_you_count, agents.review_count, agents.running), (0, 0, 0));

        let mail = b.mail.as_ref().unwrap();
        assert_eq!(mail.status, SectionStatus::Ready);
        assert!(mail.data.is_none());
        assert!(mail.hint.as_deref().unwrap().contains("7:00"));
        assert!(b.summary.contains("2 events"));
        Ok(())
    });
}

fn seed_agents(c: &Connection) -> AppResult<()> {
    testkit::repo(c, "dossier", None)?;
    for (id, title, state, archived) in
        [("t1", "Fix login", "needs_you", false), ("t2", "Write docs", "done", false), ("t3", "Old work", "done", true), ("t4", "Refactor", "working", false)]
    {
        testkit::Thread { id, title, state, archived, ..Default::default() }.insert(c)?;
    }
    let run = "INSERT INTO agents_runs(thread_id, prompt, state, reviewed, ended_at) VALUES (?1, 'p', ?2, ?3, ?4)";
    c.execute(run, params!["t2", "done", 0, "2026-10-07T01:00:00.000Z"])?;
    c.execute(run, params!["t2", "failed", 1, "2026-10-06T01:00:00.000Z"])?;
    c.execute(run, params!["t3", "done", 0, "2026-10-07T02:00:00.000Z"])?;
    c.execute(run, params!["t4", "working", 0, None::<String>])?;
    c.execute(run, params!["t1", "needs_you", 0, None::<String>])?;
    Ok(())
}

fn seed_digests(c: &Connection) -> AppResult<()> {
    let line = |n: u32| json!({"text": format!("Reply to {n}"), "account": "me@x.com", "threadId": format!("t{n}"), "link": format!("https://mail/{n}")});
    let mail = json!({
        "generatedAt": "2026-10-07T07:00:00Z", "messageCount": 9,
        "sections": [
            {"key": "action", "title": "Needs action", "items": [line(1), line(2), line(3), line(4)]},
            {"key": "fyi", "title": "FYI", "items": [line(5)]}
        ]
    });
    let news = json!({
        "generatedAt": "2026-10-07T07:00:00Z", "storyCount": 5,
        "items": [
            {"headline": "Model X ships", "summary": "A new model.", "sources": [{"name": "Lab", "url": "https://lab/x"}]},
            {"headline": "Second", "summary": "Other."}
        ]
    });
    for (kind, v) in [("mail", mail), ("news", news)] {
        c.execute("INSERT INTO integrations_digests(kind, day, json) VALUES (?1, ?2, ?3)", params![kind, TODAY, v.to_string()])?;
    }
    Ok(())
}

#[test]
fn full_brief() {
    run(|c| {
        crate::modules::workouts::seed::seed_if_empty(c, TODAY)?;
        crate::modules::study::seed::run(c)?;
        google_account(c)?;
        event(c, "e1", "Design review", &at(14), &at(15), None)?;
        seed_agents(c)?;
        seed_digests(c)?;
        c.execute("INSERT INTO study_days(day, absent) VALUES (?1, 1)", [TODAY])?;

        let b = assemble(c, &input())?;

        let study = b.study.as_ref().unwrap();
        assert_eq!(study.status, SectionStatus::Ready);
        let s = study.data.clone().unwrap();
        assert!(s.missed_school);
        assert_eq!(s.total, s.blocks.len());

        let t = data(&b.training);
        assert!(!t.title.is_empty());
        assert!(t.rest || t.sets_total > 0);
        assert!(t.protein_target > 0.0);

        let a = data(&b.agents);
        assert_eq!(a.needs_you_count, 1);
        assert_eq!(a.needs_you[0].title, "Fix login");
        assert_eq!(a.review_count, 1, "archived threads and reviewed runs are excluded");
        assert_eq!(a.review[0].thread_id, "t2");
        assert_eq!(a.running, 1);

        let m = data(&b.mail);
        assert_eq!(m.action_count, 4);
        assert_eq!(m.actions.len(), 3);
        assert_eq!(m.actions[0].text, "Reply to 1");
        // Stored before digests carried message ids: account and thread still come through.
        assert_eq!((m.actions[0].account.as_str(), m.actions[0].thread_id.as_str()), ("me@x.com", "t1"));
        assert_eq!(m.actions[0].message_id, None);
        assert_eq!(m.message_count, 9);
        assert_eq!(m.unread_count, 0, "no stored mail in Important or School");

        let n = data(&b.news);
        assert_eq!(n.headline, "Model X ships");
        assert_eq!(n.url.as_deref(), Some("https://lab/x"));
        assert_eq!(n.story_count, 2);

        assert!(b.summary.contains("1 event"));
        assert!(b.summary.contains("1 agent needs you"));
        let facts = super::focus::facts(&b, "Wednesday");
        assert!(facts.contains("Design review"));
        assert!(!facts.contains("me@x.com"), "no addresses go to the model");
        Ok(())
    });
}

/// The brief is served from the read-only connection in the app, so a full
/// brief must never write. `read_with` runs it under `PRAGMA query_only`.
#[test]
fn full_brief_never_writes() {
    let db = test_db();
    db.with(|c| {
        crate::modules::workouts::seed::seed_if_empty(c, TODAY)?;
        crate::modules::study::seed::run(c)?;
        google_account(c)?;
        event(c, "e1", "Design review", &at(14), &at(15), None)?;
        seed_agents(c)?;
        seed_digests(c)?;
        Ok(())
    })
    .unwrap();
    let b = db.read_with(|c| assemble(c, &input())).expect("a full brief reads only");
    assert!(b.training.is_some());
}
