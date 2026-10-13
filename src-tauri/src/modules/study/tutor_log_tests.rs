use super::*;
use crate::modules::study::tutor_parse::tests::{EXAMPLE_ONE, EXAMPLE_TWO};

fn conn() -> Connection {
    super::super::test_conn()
}

/// Tuesday 13 Oct 2026, ISO week 2026-W42.
fn day() -> NaiveDate {
    day::parse("2026-10-13").unwrap()
}

fn count(c: &Connection, sql: &str) -> i64 {
    c.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn note_text(c: &Connection, day: &str) -> String {
    c.query_row(
        "SELECT plain_text FROM notes_pages WHERE linked_kind = 'notes.daily' AND linked_id = ?1",
        [day],
        |r| r.get(0),
    )
    .unwrap_or_default()
}

#[test]
fn preview_writes_nothing_and_describes_example_one() {
    let c = conn();
    let o = preview(&c, day(), EXAMPLE_ONE, None, "14:05").unwrap();
    assert_eq!(o.subject, "Physics");
    assert!(!o.applied && !o.already_logged);
    assert_eq!(
        o.summary,
        vec![
            "Physics sheet for this week: not done; adds 3 missed topics.".to_string(),
            "Adds a “Tutor · Physics (14:05)” section with 5 lines to the note for Tue 13 Oct.".into(),
            "Reminders: Fri 16 Oct — Physics retry: ramp parts (b)–(d) cold, positive directions written first".into(),
            "Reminders: Thu 15 Oct — Physics retry: Two-pulley".into(),
        ]
    );
    assert_eq!(count(&c, "SELECT COUNT(*) FROM study_tutor_sessions"), 0);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM study_physics_sheets"), 0);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM notes_pages"), 0);
}

#[test]
fn apply_example_one_writes_sheet_journal_retries_and_history() {
    let mut c = conn();
    let o = apply(&mut c, day(), EXAMPLE_ONE, None, "14:05").unwrap();
    assert!(o.applied);
    let (done, topics): (bool, String) = c
        .query_row("SELECT done, miss_topics FROM study_physics_sheets WHERE week = '2026-W42'", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert!(!done);
    assert_eq!(
        topics,
        "forces on the wrong axis, sign convention vs declared positive direction (2nd day), leftover θ from a previous problem"
    );
    let journal = note_text(&c, "2026-10-13");
    assert!(journal.starts_with("Tutor · Physics (14:05)\nSAT: math 0 / rw 0\nMISSES: none"), "{journal}");
    assert_eq!(note_text(&c, "2026-10-15"), "Physics retry: Two-pulley");
    assert!(note_text(&c, "2026-10-16").starts_with("Physics retry: ramp parts"));
    assert_eq!(count(&c, "SELECT COUNT(*) FROM study_sat_count_log"), 0, "zero counts are skipped");
    let sessions = sessions_on(&c, "2026-10-13").unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].subject, "Physics");
    assert_eq!(sessions[0].retry_count, 2);
    assert_eq!(sessions[0].summary, o.summary);
}

#[test]
fn the_same_text_twice_is_refused_and_preview_flags_it() {
    let mut c = conn();
    apply(&mut c, day(), EXAMPLE_TWO, Some("Calculus tutor"), "16:30").unwrap();
    let err = apply(&mut c, day(), &format!("  {EXAMPLE_TWO}\n"), None, "16:40").unwrap_err();
    assert!(matches!(err, AppError::Conflict(ref m) if m == ALREADY_LOGGED));
    let o = preview(&c, day(), EXAMPLE_TWO, None, "16:40").unwrap();
    assert!(o.already_logged);
    assert!(o.warnings.iter().any(|w| w.starts_with(ALREADY_LOGGED)));
    assert_eq!(count(&c, "SELECT COUNT(*) FROM study_tutor_sessions"), 1);
    assert!(note_text(&c, "2026-10-13").starts_with("Tutor · Calculus tutor (16:30)"));
    // Another day is a different session.
    apply(&mut c, day::parse("2026-10-14").unwrap(), EXAMPLE_TWO, None, "16:30").unwrap();
}

#[test]
fn a_deleted_session_cannot_be_pasted_again() {
    let mut c = conn();
    let o = apply(&mut c, day(), EXAMPLE_TWO, None, "16:30").unwrap();
    c.execute("UPDATE study_tutor_sessions SET hidden = 1 WHERE id = ?1", [o.session_id.unwrap()]).unwrap();
    assert!(sessions_on(&c, "2026-10-13").unwrap().is_empty(), "gone from the history");
    let err = apply(&mut c, day(), EXAMPLE_TWO, None, "16:40").unwrap_err();
    assert!(matches!(err, AppError::Conflict(_)), "its counts are still applied, so a re-paste is refused");
}

#[test]
fn sat_misses_albert_and_sheet_merge() {
    let mut c = conn();
    write::set_sheet(&c, "2026-W42", false, "inclines, forces on the wrong axis").unwrap();
    let raw = "SAT: math 12 / rw 5
MISSES: adv math | careless | sign
geometry | concept gap
nonsense | careless
CALC: Unit 2 3 Albert sets done
PHYSICS: sheet done yes; missed topics: Forces on the wrong axis, pulleys";
    let o = apply(&mut c, day(), raw, None, "09:00").unwrap();
    assert_eq!(o.summary[0], "Adds 12 SAT math questions and 5 reading and writing questions.");
    assert_eq!(o.summary[1], "Logs 2 missed questions: Adv Math · careless, Geo/Trig · concept gap.");
    assert_eq!(o.summary[2], "Marks the Albert sets for Unit 2 · Derivatives as done.");
    assert_eq!(o.summary[3], "Physics sheet for this week: marked done; adds 1 missed topic.");
    assert_eq!(o.warnings.len(), 1, "{:?}", o.warnings);
    assert_eq!(count(&c, "SELECT COALESCE(SUM(delta), 0) FROM study_sat_count_log WHERE section = 'math'"), 12);
    assert_eq!(count(&c, "SELECT COALESCE(SUM(delta), 0) FROM study_sat_count_log WHERE section = 'rw'"), 5);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM study_sat_errors WHERE day = '2026-10-13'"), 2);
    assert_eq!(count(&c, "SELECT after_done FROM study_albert_sets WHERE unit LIKE 'Unit 2 %'"), 1);
    assert_eq!(count(&c, "SELECT after_done FROM study_albert_sets WHERE unit LIKE 'Unit 1 %'"), 0);
    let (done, topics): (bool, String) = c
        .query_row("SELECT done, miss_topics FROM study_physics_sheets WHERE week = '2026-W42'", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert!(done);
    assert_eq!(topics, "inclines, forces on the wrong axis, pulleys");
}

#[test]
fn unknown_albert_unit_warns_and_one_section_sat_reads_naturally() {
    let c = conn();
    let o = preview(&c, day(), "SAT: rw 1\nCALC: Unit 9 2 sets done", None, "09:00").unwrap();
    assert_eq!(o.summary[0], "Adds 1 SAT reading and writing question.");
    assert!(o.warnings.iter().any(|w| w.contains("Unit 9")));
}

#[test]
fn a_failed_write_rolls_everything_back() {
    let mut c = conn();
    c.execute_batch("DROP TABLE study_tutor_sessions; CREATE TABLE study_tutor_sessions (id INTEGER PRIMARY KEY, day TEXT NOT NULL, subject TEXT NOT NULL, raw TEXT NOT NULL, parsed_json TEXT NOT NULL CHECK (0), created_at TEXT NOT NULL DEFAULT '')").unwrap();
    assert!(apply(&mut c, day(), "SAT: math 4 / rw 0\nNEXT: retry tomorrow: logs", None, "09:00").is_err());
    assert_eq!(count(&c, "SELECT COALESCE(SUM(delta), 0) FROM study_sat_count_log WHERE section = 'math'"), 0);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM notes_pages"), 0);
}
