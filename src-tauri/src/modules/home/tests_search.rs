//! ⌘K search: escaping, snippets, ranking, caps and grouping.

use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection};

use super::search::*;
use crate::modules::agents::testkit;
use crate::modules::test_db;
use crate::core::error::AppResult;
use crate::core::time::fmt_utc;

fn now() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-10-07T08:00:00Z").unwrap().into()
}

fn run(f: impl FnOnce(&mut Connection) -> AppResult<()>) {
    test_db().with(f).unwrap();
}

fn course(c: &Connection, name: &str) -> AppResult<()> {
    c.execute("INSERT INTO study_courses(name) VALUES (?1)", [name])?;
    Ok(())
}

fn titles(r: &SearchResults, group: &str) -> Vec<String> {
    r.groups
        .iter()
        .find(|g| g.key == group)
        .map(|g| g.items.iter().map(|i| i.title.clone()).collect())
        .unwrap_or_default()
}

#[test]
fn escapes_like_wildcards() {
    assert_eq!(like_escape(r"50%_a\b"), r"50\%\_a\\b");
    let p = Pattern::new("  x%  ");
    assert_eq!((p.exact.as_str(), p.prefix.as_str(), p.contains.as_str()), ("x%", r"x\%%", r"%x\%%"));
    run(|c| {
        for n in ["100% done", "1000 days", "a_b", "axb", r"back\slash", "backXslash"] {
            course(c, n)?;
        }
        let r = search(c, "100%", 5, now())?;
        assert_eq!(titles(&r, "study"), vec!["100% done"]);
        let r = search(c, "a_b", 5, now())?;
        assert_eq!(titles(&r, "study"), vec!["a_b"]);
        let r = search(c, r"k\s", 5, now())?;
        assert_eq!(titles(&r, "study"), vec![r"back\slash"]);
        // Quotes and FTS syntax are harmless.
        assert!(search(c, "\"); DROP TABLE study_courses; --", 5, now()).is_ok());
        assert!(search(c, "NEAR(a b) OR *", 5, now()).is_ok());
        Ok(())
    });
}

#[test]
fn empty_and_oversized_queries() {
    run(|c| {
        assert!(search(c, "   ", 5, now())?.groups.is_empty());
        assert!(search(c, &"x".repeat(MAX_QUERY_CHARS + 1), 5, now()).is_err());
        Ok(())
    });
}

#[test]
fn ranks_and_snippets() {
    assert_eq!(rank_title("Physics", "physics"), RANK_EXACT);
    assert_eq!(rank_title("Physics Honors", "physics"), RANK_PREFIX);
    assert_eq!(rank_title("AP Physics", "physics"), RANK_CONTAINS);
    assert_eq!(rank_title("Calculus", "physics"), RANK_BODY);

    let s = snippet("Some long preamble text that goes on and on before the Rocket launch happens today", "rocket");
    assert!(s.starts_with('…'));
    assert!(s.contains("\u{2}Rocket\u{3}"));
    assert!(!snippet("no match here", "zzz").contains(HL_START));
    // Stored control characters can never fake a marker.
    assert_eq!(snippet("a\u{2}b\u{3}c", "zzz"), "abc");
    assert_eq!(clean_text("  a \n\t b  "), "a b");
}

#[test]
fn orders_exact_prefix_contains_body() {
    run(|c| {
        for n in ["AP Physics", "Calculus", "Physics Honors", "Physics"] {
            course(c, n)?;
        }
        c.execute(
            "INSERT INTO study_sat_errors(day, domain, cause, note) VALUES ('2026-10-01', 'Algebra', 'misread', 'mixed up physics units')",
            [],
        )?;
        let r = search(c, "physics", 5, now())?;
        assert_eq!(
            titles(&r, "study"),
            vec!["Physics", "Physics Honors", "AP Physics", "SAT note · Algebra"]
        );
        let sat = &r.groups[0].items[3];
        assert_eq!((sat.kind, sat.rank, sat.route.as_str()), ("sat_error", RANK_BODY, "/study/sat"));
        assert!(sat.snippet.contains("\u{2}physics\u{3}"));
        Ok(())
    });
}

#[test]
fn caps_each_source_and_group() {
    run(|c| {
        for i in 0..8 {
            course(c, &format!("Course {i}"))?;
        }
        let r = search(c, "course", 3, now())?;
        assert_eq!(titles(&r, "study").len(), 3);
        let r = search(c, "course", 500, now())?;
        assert_eq!(titles(&r, "study").len(), 8, "cap is clamped to MAX_CAP, not rejected");
        Ok(())
    });
}

fn seed_mixed(c: &Connection) -> AppResult<()> {
    let ts = "2026-10-06T10:00:00.000Z";
    c.execute(
        "INSERT INTO notes_pages(id, title, plain_text, created_at, updated_at) VALUES ('n1', 'Rocket', 'launch plan', ?1, ?1)",
        [ts],
    )?;
    c.execute(
        "INSERT INTO integrations_mail(id, account, thread_id, from_name, from_addr, subject, snippet, date, fetched_at)
         VALUES ('m1', 'me@x.com', 't1', 'Ana', 'ana@x.com', 'About the rocket launch', 'see the rocket notes', ?1, ?1),
                ('m2', 'gone@x.com', 't9', 'Bo', 'bo@x.com', 'Rocket mail from a removed account', '', ?1, ?1)",
        [ts],
    )?;
    c.execute(
        "INSERT INTO integrations_news_items(url, title, source_id, source_name, published, summary, cluster_id, fetched_at)
         VALUES ('https://n/1', 'Lab news', 'lab', 'Lab', ?1, 'A rocket-powered model', 'c1', ?1)",
        [ts],
    )?;
    testkit::repo(c, "dossier", None)?;
    testkit::Thread { id: "t1", title: "Rocket fix", branch: "dossier/rocket", ..Default::default() }.insert(c)?;
    testkit::Thread { id: "t2", title: "Login bug", branch: "dossier/login", ..Default::default() }.insert(c)?;
    let run = "INSERT INTO agents_runs(thread_id, prompt, result_text, state) VALUES (?1, ?2, ?3, 'done')";
    c.execute(run, params!["t1", "make the rocket fly", None::<String>])?;
    c.execute(run, params!["t2", "fix login", "Also touched the rocket config."])?;
    c.execute(
        "INSERT INTO notes_comments(id, target_kind, target_id, body, created_at, updated_at)
         VALUES ('c1', 'agents.run', '7', 'Check the rocket\nsecond line', ?1, ?1)",
        [ts],
    )?;
    c.execute("INSERT INTO integrations_google_accounts(email) VALUES ('me@x.com')", [])?;
    c.execute("INSERT INTO integrations_calendars(account, calendar_id, name, visible) VALUES ('me@x.com', 'p', 'Main', 1)", [])?;
    let ev = "INSERT INTO integrations_events(source, account, calendar_id, event_id, title, start_at, end_at)
              VALUES ('google', 'me@x.com', 'p', ?1, ?2, ?3, ?3)";
    c.execute(ev, params!["e1", "Rocket review", fmt_utc(now() + Duration::days(1))])?;
    c.execute(ev, params!["e2", "Rocket far away", fmt_utc(now() + Duration::days(90))])?;
    c.execute_batch(
        "INSERT INTO workouts_program_version(id, effective_from) VALUES (1, '2026-01-01');
         INSERT INTO workouts_program_day(id, version_id, day_key, dow, title, position) VALUES (1, 1, 'mon', 1, 'Push', 0);",
    )?;
    c.execute(
        "INSERT INTO workouts_program_exercise(day_id, exercise_key, position, name, sets, rep_low, rep_high, muscle)
         VALUES (1, 'mon-rocket', 0, 'Rocket press', 3, 6, 8, 'Chest')",
        [],
    )?;
    Ok(())
}

#[test]
fn groups_across_modules() {
    run(|c| {
        seed_mixed(c)?;
        let r = search(c, "rocket", 5, now())?;
        let keys: Vec<&str> = r.groups.iter().map(|g| g.key).collect();
        // Exact-title groups first (notes), then prefix groups in default order.
        assert_eq!(keys[0], "notes");
        for k in ["agents", "calendar", "mail", "news", "comments", "training"] {
            assert!(keys.contains(&k), "missing group {k}: {keys:?}");
        }
        let pos = |k: &str| keys.iter().position(|x| *x == k).unwrap();
        assert!(pos("agents") < pos("mail"), "prefix (agents) before contains (mail)");
        assert!(pos("mail") < pos("news"), "contains (mail) before body-only (news)");

        let note = &r.groups[0].items[0];
        assert_eq!((note.kind, note.route.as_str(), note.rank), ("note", "/notes/n1", RANK_EXACT));

        // Thread title and run prompt both match t1: reported once; t2 via its result text.
        assert_eq!(titles(&r, "agents"), vec!["Rocket fix", "Login bug"]);
        let agents = r.groups.iter().find(|g| g.key == "agents").unwrap();
        assert_eq!(agents.items[1].route, "/agents/t2");
        assert!(agents.items[1].snippet.contains("\u{2}rocket\u{3}"));

        assert_eq!(titles(&r, "calendar"), vec!["Rocket review"], "outside ±60 days is skipped");
        assert_eq!(titles(&r, "mail"), vec!["About the rocket launch"], "mail of a removed account is not searched");
        let mail = &r.groups.iter().find(|g| g.key == "mail").unwrap().items[0];
        assert_eq!(mail.href.as_deref(), Some("https://mail.google.com/mail/u/me@x.com/#inbox/t1"));
        assert_eq!(mail.subtitle, "Ana");
        let comment = &r.groups.iter().find(|g| g.key == "comments").unwrap().items[0];
        assert_eq!((comment.title.as_str(), comment.route.as_str()), ("Check the rocket", "/review?run=7"));
        assert_eq!(titles(&r, "training"), vec!["Rocket press"]);
        for g in &r.groups {
            for i in &g.items {
                assert!(!i.title.contains('<'), "never HTML");
            }
        }
        Ok(())
    });
}
