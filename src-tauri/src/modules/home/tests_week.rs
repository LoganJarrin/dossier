//! Weekly Review assembly against an in-memory database: empty and full.

use chrono::NaiveDate;
use rusqlite::{params, Connection};

use super::brief::SectionStatus;
use crate::modules::agents::testkit;
use crate::modules::test_db;
use super::week::{assemble, WeekInput, WeekReview};
use crate::core::day::WeekRange;
use super::week_reflection::{facts, save, ReflectionInput};
use crate::core::error::AppResult;
use crate::modules::workouts::calc::program::day_on;
use crate::modules::workouts::calc::review::DayState;
use crate::modules::workouts::repo::load::load_dataset;

/// A Wednesday; its week runs 2026-10-05 … 2026-10-11.
const TODAY: &str = "2026-10-07";
const IN_WEEK: &str = "2026-10-07T12:00:00.000Z";

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn input() -> WeekInput {
    WeekInput { range: WeekRange::containing(d(TODAY)), today: d(TODAY) }
}

fn run(f: impl FnOnce(&mut Connection) -> AppResult<()>) {
    test_db().with(f).unwrap();
}

#[test]
fn empty_week_degrades_to_hints() {
    run(|c| {
        let w: WeekReview = assemble(c, &input())?;
        assert_eq!((w.week_start.as_str(), w.week_end.as_str()), ("2026-10-05", "2026-10-11"));
        assert_eq!((w.prev_start.as_str(), w.next_start.as_str()), ("2026-09-28", "2026-10-12"));
        assert_eq!(w.iso_week, "2026-W41");
        assert!(w.is_current && !w.is_future);
        assert_eq!(w.agents.status, SectionStatus::Setup);
        assert_eq!(w.training.status, SectionStatus::Setup);
        assert_eq!(w.study.status, SectionStatus::Ready);
        let notes = w.notes.data.as_ref().unwrap();
        assert_eq!((notes.created, notes.edited), (0, 0));
        assert!(w.next_week.hint.as_deref().unwrap_or_default().contains("Settings"));
        assert_eq!(w.reflection.week_start, "2026-10-05");
        assert!(w.reflection.summary.is_none());
        Ok(())
    });
}

fn seed_agents(c: &Connection) -> AppResult<()> {
    let dossier = testkit::repo(c, "dossier", None)?;
    let progress = testkit::repo(c, "habits", None)?;
    for (id, repo_id, title, state) in [("t1", dossier, "Weekly page", "done"), ("t2", dossier, "Old fix", "needs_you"), ("t3", progress, "Charts", "failed")] {
        testkit::Thread { id, repo_id, title, state, ..Default::default() }.insert(c)?;
    }
    let run = "INSERT INTO agents_runs(thread_id, prompt, state, cost_usd, ended_at, created_at)
               VALUES (?1, 'p', ?2, ?3, ?4, '2026-09-01T00:00:00.000Z')";
    c.execute(run, params!["t1", "done", Some(0.5), Some(IN_WEEK)])?;
    c.execute(run, params!["t1", "failed", None::<f64>, Some("2026-10-06T12:00:00.000Z")])?;
    c.execute(run, params!["t2", "done", Some(9.0), Some("2026-09-20T12:00:00.000Z")])?;
    c.execute(run, params!["t2", "needs_you", None::<f64>, None::<String>])?;
    c.execute(run, params!["t3", "failed", Some(0.25), Some("2026-10-08T12:00:00.000Z")])?;
    c.execute(
        "INSERT INTO agents_remote_sessions(source, session_id, repo_id, state, updated_at)
         VALUES ('gh', 'claude/a', 1, 'pr_open', ?1), ('gh', 'claude/b', 1, 'pr_open', '2026-09-01T00:00:00.000Z')",
        [IN_WEEK],
    )?;
    Ok(())
}

fn seed_notes(c: &Connection) -> AppResult<()> {
    let page = "INSERT INTO notes_pages(id, title, created_at, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5)";
    c.execute(page, params!["n1", "Plan", IN_WEEK, IN_WEEK, None::<String>])?;
    c.execute(page, params!["n2", "", "2026-09-01T00:00:00.000Z", IN_WEEK, None::<String>])?;
    c.execute(page, params!["n3", "Old", "2026-09-01T00:00:00.000Z", "2026-09-02T00:00:00.000Z", None::<String>])?;
    c.execute(page, params!["n4", "Trashed", IN_WEEK, IN_WEEK, Some(IN_WEEK)])?;
    Ok(())
}

fn seed_study(c: &mut Connection) -> AppResult<()> {
    crate::modules::study::seed::run(c)?;
    c.execute("INSERT INTO study_days(day) VALUES ('2026-10-06')", [])?;
    c.execute("INSERT INTO study_day_blocks VALUES ('2026-10-06', 'm', 1), ('2026-10-06', 's', 1)", [])?;
    c.execute(
        "INSERT INTO study_sat_count_log(day, section, delta, kind) VALUES
         ('2026-10-06', 'math', 10, 'bump'), ('2026-10-08', 'rw', 5, 'bump'),
         ('2026-10-06', 'math', 100, 'baseline'), ('2026-09-30', 'math', 7, 'bump')",
        [],
    )?;
    c.execute(
        "INSERT INTO study_sat_errors(day, domain, cause) VALUES
         ('2026-10-06', 'Algebra', 'misread'), ('2026-10-07', 'Algebra', 'timing'), ('2026-10-09', 'Geometry', 'careless'),
         ('2026-09-30', 'Algebra', 'careless')",
        [],
    )?;
    c.execute("INSERT INTO study_bluebook_tests(day, rw, math) VALUES ('2026-10-10', 650, 700)", [])?;
    c.execute(
        "INSERT INTO study_assessments(course_id, day, standard) SELECT id, '2026-10-14', 'Unit 3' FROM study_courses WHERE kind = 'precalc'",
        [],
    )?;
    c.execute("INSERT INTO study_reviews(week, worked) VALUES ('2026-W41', 'Tutorials')", [])?;
    Ok(())
}

/// Two Mondays of the same lift, heavier this week. Returns the lift's name.
fn seed_training(c: &mut Connection) -> AppResult<String> {
    crate::modules::workouts::seed::seed_if_empty(c, "2026-09-01")?;
    let data = load_dataset(c)?;
    let ex = day_on(&data, "2026-10-05").exercises.first().cloned().expect("Monday is a training day");
    let set = "INSERT INTO workouts_set_entry(date, exercise_key, idx, weight, reps) VALUES (?1, ?2, 0, ?3, 8)";
    c.execute(set, params!["2026-09-28", ex.id, 90.0])?;
    c.execute(set, params!["2026-10-05", ex.id, 100.0])?;
    Ok(ex.name)
}

fn seed_calendar(c: &Connection) -> AppResult<()> {
    c.execute("INSERT INTO integrations_google_accounts(email) VALUES ('me@x.com')", [])?;
    c.execute(
        "INSERT INTO integrations_calendars(account, calendar_id, name, visible) VALUES ('me@x.com', 'p', 'Main', 1)",
        [],
    )?;
    c.execute(
        "INSERT INTO integrations_events(source, account, calendar_id, event_id, title, start_at, end_at)
         VALUES ('google', 'me@x.com', 'p', 'e1', 'Orchestra', '2026-10-13T12:00:00Z', '2026-10-13T13:00:00Z'),
                ('google', 'me@x.com', 'p', 'e2', 'This week', ?1, '2026-10-07T13:00:00Z')",
        [IN_WEEK],
    )?;
    Ok(())
}

#[test]
fn full_week() {
    run(|c| {
        seed_agents(c)?;
        seed_notes(c)?;
        seed_study(c)?;
        let lift = seed_training(c)?;
        seed_calendar(c)?;
        let w = assemble(c, &input())?;

        let a = w.agents.data.as_ref().expect("agents ready");
        assert_eq!((a.finished, a.failed, a.runs, a.prs_open), (1, 2, 3, 1));
        assert_eq!(a.cost_usd, Some(0.75));
        assert_eq!(a.merged, Some(0));
        assert_eq!(a.repos[0].repo, "dossier");
        assert_eq!((a.repos[0].runs, a.repos[0].prs_open), (2, 1));
        assert_eq!(a.needs_you_count, 1);
        assert_eq!((a.usage_totals.runs, a.prev_usage_totals.runs), (3, 0));
        assert_eq!(a.usage[0].repo, "dossier");
        assert_eq!(a.usage[0].prev_run_time_ms, Some(0));

        let n = w.notes.data.as_ref().unwrap();
        assert_eq!((n.created, n.edited), (1, 1));
        assert_eq!(n.created_pages[0].title, "Plan");
        assert_eq!(n.edited_pages[0].title, "Untitled");

        let s = w.study.data.as_ref().unwrap();
        let group = |g: &str| s.groups.iter().find(|x| x.group == g).map(|x| (x.done, x.planned));
        assert_eq!(group("precalc"), Some((1, 2)));
        // The history videos come every school day; the History session on Tue and Thu.
        assert_eq!(group("history"), Some((1, 7)));
        assert_eq!((s.sat.math, s.sat.rw), (10, 5));
        assert_eq!(s.miss_count, 3);
        assert_eq!(s.misses[0].domain, "Algebra");
        assert_eq!(s.bluebook.len(), 1);
        assert_eq!(s.next_tests[0].title, "Unit 3");
        assert_eq!(s.review.as_ref().map(|r| r.worked.as_str()), Some("Tutorials"));

        let t = w.training.data.as_ref().expect("training ready");
        assert_eq!(t.cells.len(), 7);
        assert_eq!(t.cells[0].state, DayState::Trained);
        assert!(t.done >= 1 && t.planned >= t.done);
        assert_eq!(t.prs.len(), 1);
        assert_eq!((t.prs[0].name.as_str(), t.prs[0].date.as_str()), (lift.as_str(), "2026-10-05"));
        assert_eq!(t.lifts[0].name, lift);

        let next = w.next_week.data.as_ref().unwrap();
        assert_eq!(w.next_week.hint, None);
        assert_eq!(next.events.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), vec!["Orchestra"]);
        assert_eq!(next.tests.len(), 1);
        Ok(())
    });
}

#[test]
fn summary_facts_hold_counts_and_titles_only() {
    run(|c| {
        seed_agents(c)?;
        seed_notes(c)?;
        let input_text = ReflectionInput { went_well: "Private win".into(), slipped: "x".into(), focus: "y".into() };
        save(c, "2026-10-05", &input_text)?;
        let w = assemble(c, &input())?;
        assert_eq!(w.reflection.went_well, "Private win");
        let f = facts(&w);
        assert!(f.contains("Repo dossier: 2 runs"));
        assert!(f.contains("New pages: Plan."));
        assert!(!f.contains("Private win"), "reflection text stays local");
        assert!(!f.contains("0.75"), "costs are not sent");
        Ok(())
    });
}

#[test]
fn a_future_week_counts_nothing_done() {
    run(|c| {
        seed_training(c)?;
        let ahead = WeekInput { range: WeekRange::containing(d("2026-10-21")), ..input() };
        let w = assemble(c, &ahead)?;
        assert!(w.is_future && !w.is_current);
        let t = w.training.data.as_ref().unwrap();
        assert_eq!(t.done, 0);
        assert!(t.cells.iter().all(|c| matches!(c.state, DayState::Future | DayState::Rest)));
        Ok(())
    });
}
