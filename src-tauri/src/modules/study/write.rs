//! Every write of a study record, with its validation and text limits in one
//! place. Commands, the tutor-session logger and the dataset import all go
//! through these, so a field is cleaned the same way whoever writes it.
//! Validation failures are `AppError::Invalid` (or `NotFound` for a missing
//! parent), sentences the UI can show as they are.

use rusqlite::{params, Connection, OptionalExtension};

use super::domain::{next_milestone_status, SECTION_SCORE_MAX, SECTION_SCORE_MIN};
use super::vocab::{self, CAUSES, DOMAINS};
use super::{guards, store};
use crate::core::error::{AppError, AppResult};
use crate::core::{day, time};

pub const DAY_NOTE_MAX: usize = 280;
pub const BLOCK_KEY_MAX: usize = 32;
pub const COURSE_NAME_MAX: usize = 80;
pub const STANDARD_MAX: usize = 120;
pub const SCORE_MAX: usize = 24;
pub const SAT_NOTE_MAX: usize = 280;
pub const BLUEBOOK_NOTES_MAX: usize = 280;
pub const ALBERT_UNIT_MAX: usize = 80;
/// One limit for the Physics sheet's missed topics, typed or merged in by a tutor session.
pub const SHEET_TOPICS_MAX: usize = 1000;
pub const EVENT_TITLE_MAX: usize = 120;
pub const CLASS_NAME_MAX: usize = 80;
pub const FLIGHT_TEXT_MAX: usize = 200;
pub const REVIEW_FIELD_MAX: usize = 200;
pub const APP_CHECK_KEY_MAX: usize = 32;
pub const EVENT_KINDS: [&str; 2] = ["test", "event"];

fn date(value: &str, field: &str) -> AppResult<String> {
    guards::day(value, field).map(day::fmt)
}

// ---------------------------------------------------------------- days

pub fn set_day_note(c: &Connection, day: &str, broke: &str) -> AppResult<()> {
    let day = date(day, "day")?;
    store::ensure_day(c, &day)?;
    c.execute("UPDATE study_days SET broke = ?2 WHERE day = ?1", params![day, guards::clean_text(broke, DAY_NOTE_MAX)])?;
    store::prune_day(c, &day)
}

/// Missed school. A missed day changes nothing else: it renders like any other.
pub fn set_absent(c: &Connection, day: &str, absent: bool) -> AppResult<()> {
    let day = date(day, "day")?;
    store::ensure_day(c, &day)?;
    c.execute("UPDATE study_days SET absent = ?2 WHERE day = ?1", params![day, absent])?;
    store::prune_day(c, &day)
}

// ---------------------------------------------------------------- courses

pub struct CourseIn<'a> {
    pub name: &'a str,
    /// Anything but a known course kind is stored as no kind.
    pub kind: Option<&'a str>,
    pub reassess_deadline: &'a str,
    /// None puts the course last.
    pub ord: Option<i64>,
    pub archived: bool,
}

pub fn add_course(c: &Connection, course: &CourseIn) -> AppResult<i64> {
    let name = guards::require_text(course.name, "course name", COURSE_NAME_MAX)?;
    let kind = course.kind.filter(|k| vocab::course_kind(k).is_some());
    let deadline = guards::optional_day(course.reassess_deadline, "reassessment deadline")?;
    let ord = match course.ord {
        Some(o) => o,
        None => c.query_row("SELECT COALESCE(MAX(ord) + 1, 0) FROM study_courses", [], |r| r.get(0))?,
    };
    c.execute(
        "INSERT INTO study_courses(name, kind, reassess_deadline, ord, archived) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![name, kind, deadline, ord, course.archived],
    )?;
    Ok(c.last_insert_rowid())
}

/// An empty date clears the deadline.
pub fn set_course_deadline(c: &Connection, id: i64, date: &str) -> AppResult<()> {
    let date = guards::optional_day(date, "reassessment deadline")?;
    store::touched(c.execute("UPDATE study_courses SET reassess_deadline = ?2 WHERE id = ?1", params![id, date])?, "that course")
}

/// Archiving keeps the evidence but takes the course off Today, upcoming and reminders.
pub fn set_course_archived(c: &Connection, id: i64, archived: bool) -> AppResult<()> {
    store::touched(c.execute("UPDATE study_courses SET archived = ?2 WHERE id = ?1", params![id, archived])?, "that course")
}

pub fn delete_course(c: &Connection, id: i64) -> AppResult<()> {
    store::touched(c.execute("DELETE FROM study_courses WHERE id = ?1", [id])?, "that course")
}

// ---------------------------------------------------------------- assessments

pub struct AssessmentIn<'a> {
    pub course_id: i64,
    pub day: &'a str,
    pub standard: &'a str,
    pub score: &'a str,
    /// The score before a reassessment; empty when there was none.
    pub first_score: &'a str,
    pub reassessed: bool,
    pub practiced: bool,
}

impl<'a> AssessmentIn<'a> {
    /// A new, unscored and unflagged assessment.
    pub fn new(course_id: i64, day: &'a str, standard: &'a str, score: &'a str) -> Self {
        AssessmentIn { course_id, day, standard, score, first_score: "", reassessed: false, practiced: false }
    }
}

pub fn add_assessment(c: &Connection, a: &AssessmentIn) -> AppResult<i64> {
    let day = date(a.day, "date")?;
    let standard = guards::require_text(a.standard, "standard", STANDARD_MAX)?;
    let score = guards::clean_text(a.score, SCORE_MAX);
    let first = guards::clean_text(a.first_score, SCORE_MAX);
    let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM study_courses WHERE id = ?1)", [a.course_id], |r| r.get(0))?;
    if !exists {
        return Err(AppError::not_found("that course"));
    }
    c.execute(
        "INSERT INTO study_assessments(course_id, day, standard, score_text, score_num, first_score_text, first_score_num, reassessed, practiced)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            a.course_id,
            day,
            standard,
            score,
            guards::parse_score(&score),
            first,
            guards::parse_score(&first),
            a.reassessed,
            a.practiced
        ],
    )?;
    Ok(c.last_insert_rowid())
}

/// Record a score. On a reassessed test, the first score is kept aside the
/// first time it is replaced, so the trajectory doesn't lose it.
pub fn set_score(c: &Connection, id: i64, score: &str) -> AppResult<()> {
    let score = guards::clean_text(score, SCORE_MAX);
    c.execute(
        "UPDATE study_assessments SET first_score_text = score_text, first_score_num = score_num
         WHERE id = ?1 AND reassessed = 1 AND first_score_text = '' AND score_text != '' AND score_text != ?2",
        params![id, score],
    )?;
    let n = c.execute(
        "UPDATE study_assessments SET score_text = ?2, score_num = ?3 WHERE id = ?1",
        params![id, score, guards::parse_score(&score)],
    )?;
    store::touched(n, "that assessment")
}

/// Omitted flags are left alone. A test can only be reassessed once it has a first score.
pub fn set_assessment_flags(c: &Connection, id: i64, reassessed: Option<bool>, practiced: Option<bool>) -> AppResult<()> {
    if reassessed == Some(true) {
        let scored: Option<bool> = c
            .query_row("SELECT score_text != '' FROM study_assessments WHERE id = ?1", [id], |r| r.get(0))
            .optional()?;
        match scored {
            None => return store::touched(0, "that assessment"),
            Some(false) => return Err(AppError::invalid("Add the first score before marking it reassessed.")),
            Some(true) => {}
        }
    }
    let n = c.execute(
        "UPDATE study_assessments SET reassessed = COALESCE(?2, reassessed), practiced = COALESCE(?3, practiced)
         WHERE id = ?1",
        params![id, reassessed, practiced],
    )?;
    store::touched(n, "that assessment")
}

/// Delete an assessment and its reminder record, so a new assessment that
/// reuses the id still gets its reminder.
pub fn delete_assessment(c: &Connection, id: i64) -> AppResult<()> {
    let n = c.execute("DELETE FROM study_assessments WHERE id = ?1", [id])?;
    c.execute("DELETE FROM study_reminders_sent WHERE key = ?1", [format!("assessment:{id}")])?;
    store::touched(n, "that assessment")
}

// ---------------------------------------------------------------- calendar entries

/// A test or event written into the calendar by hand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryIn {
    pub day: String,
    pub start: String,
    pub end: String,
    pub title: String,
    pub kind: String,
    pub class_name: String,
}

pub fn clean_entry(e: &EntryIn) -> AppResult<EntryIn> {
    let out = EntryIn {
        day: date(&e.day, "date")?,
        start: guards::time_hm(&e.start, "start")?,
        end: guards::time_hm(&e.end, "end")?,
        title: guards::require_text(&e.title, "title", EVENT_TITLE_MAX)?,
        kind: guards::one_of(&e.kind, &EVENT_KINDS, "type")?,
        class_name: guards::clean_text(&e.class_name, CLASS_NAME_MAX),
    };
    if !out.start.is_empty() && !out.end.is_empty() && out.end < out.start {
        return Err(AppError::invalid("end is before start"));
    }
    Ok(out)
}

pub fn add_calendar_event(c: &Connection, e: &EntryIn) -> AppResult<i64> {
    let e = clean_entry(e)?;
    c.execute(
        "INSERT INTO study_calendar_events(day, start_time, end_time, title, kind, class_name) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![e.day, e.start, e.end, e.title, e.kind, e.class_name],
    )?;
    Ok(c.last_insert_rowid())
}

pub fn delete_calendar_event(c: &Connection, id: i64) -> AppResult<()> {
    store::touched(c.execute("DELETE FROM study_calendar_events WHERE id = ?1", [id])?, "that event")
}

// ---------------------------------------------------------------- SAT

pub struct SatErrorIn<'a> {
    pub day: &'a str,
    pub domain: &'a str,
    pub cause: &'a str,
    pub note: &'a str,
    pub resolved: bool,
}

pub fn add_sat_error(c: &Connection, e: &SatErrorIn) -> AppResult<i64> {
    let day = date(e.day, "date")?;
    let domain = guards::one_of(e.domain, &DOMAINS, "domain")?;
    let cause = guards::one_of(e.cause, &CAUSES, "cause")?;
    c.execute(
        "INSERT INTO study_sat_errors(day, domain, cause, note, resolved) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![day, domain, cause, guards::clean_text(e.note, SAT_NOTE_MAX), e.resolved],
    )?;
    Ok(c.last_insert_rowid())
}

pub fn update_sat_error(c: &Connection, id: i64, note: &str, resolved: bool) -> AppResult<()> {
    let n = c.execute(
        "UPDATE study_sat_errors SET note = ?2, resolved = ?3 WHERE id = ?1",
        params![id, guards::clean_text(note, SAT_NOTE_MAX), resolved],
    )?;
    store::touched(n, "that miss")
}

pub fn delete_sat_error(c: &Connection, id: i64) -> AppResult<()> {
    store::touched(c.execute("DELETE FROM study_sat_errors WHERE id = ?1", [id])?, "that miss")
}

/// A Bluebook practice test. A section score is blank or a real scaled score.
pub fn add_bluebook(c: &Connection, day: &str, rw: Option<f64>, math: Option<f64>, notes: &str) -> AppResult<i64> {
    let day = date(day, "test date")?;
    let rw = guards::section_score(rw, "R&W score", SECTION_SCORE_MIN, SECTION_SCORE_MAX)?;
    let math = guards::section_score(math, "Math score", SECTION_SCORE_MIN, SECTION_SCORE_MAX)?;
    c.execute(
        "INSERT INTO study_bluebook_tests(day, rw, math, notes) VALUES (?1, ?2, ?3, ?4)",
        params![day, rw, math, guards::clean_text(notes, BLUEBOOK_NOTES_MAX)],
    )?;
    Ok(c.last_insert_rowid())
}

pub fn delete_bluebook(c: &Connection, id: i64) -> AppResult<()> {
    store::touched(c.execute("DELETE FROM study_bluebook_tests WHERE id = ?1", [id])?, "that test")
}

// ---------------------------------------------------------------- practice

/// An Albert.io unit. None for `ord` puts it last.
pub fn add_albert(c: &Connection, unit: &str, ord: Option<i64>, before: bool, after: bool) -> AppResult<i64> {
    let unit = guards::require_text(unit, "unit", ALBERT_UNIT_MAX)?;
    let ord = match ord {
        Some(o) => o,
        None => c.query_row("SELECT COALESCE(MAX(ord) + 1, 0) FROM study_albert_sets", [], |r| r.get(0))?,
    };
    c.execute(
        "INSERT INTO study_albert_sets(unit, before_done, after_done, ord) VALUES (?1, ?2, ?3, ?4)",
        params![unit, before, after, ord],
    )?;
    Ok(c.last_insert_rowid())
}

/// Set either Albert flag of one unit; None leaves that flag as it is.
pub fn set_albert_flags(c: &Connection, id: i64, before: Option<bool>, after: Option<bool>) -> AppResult<()> {
    let n = c.execute(
        "UPDATE study_albert_sets SET before_done = COALESCE(?2, before_done), after_done = COALESCE(?3, after_done)
         WHERE id = ?1",
        params![id, before, after],
    )?;
    store::touched(n, "that unit")
}

pub fn delete_albert(c: &Connection, id: i64) -> AppResult<()> {
    store::touched(c.execute("DELETE FROM study_albert_sets WHERE id = ?1", [id])?, "that unit")
}

/// Upsert by week. A week that is neither done nor annotated is removed, not stored empty.
pub fn set_sheet(c: &Connection, week: &str, done: bool, topics: &str) -> AppResult<()> {
    let week = guards::week_key(week, "week")?;
    let topics = guards::clean_text(topics, SHEET_TOPICS_MAX);
    if guards::is_blank_sheet(done, &topics) {
        c.execute("DELETE FROM study_physics_sheets WHERE week = ?1", [&week])?;
        return Ok(());
    }
    c.execute(
        "INSERT INTO study_physics_sheets(week, done, miss_topics) VALUES (?1, ?2, ?3)
         ON CONFLICT(week) DO UPDATE SET done = excluded.done, miss_topics = excluded.miss_topics",
        params![week, done, topics],
    )?;
    Ok(())
}

// ---------------------------------------------------------------- build

/// not started → active → done → not started. Returns the new status.
pub fn cycle_milestone(c: &Connection, slug: &str) -> AppResult<i64> {
    let status: Option<i64> =
        c.query_row("SELECT status FROM study_milestones WHERE slug = ?1", [slug], |r| r.get(0)).optional()?;
    let Some(status) = status else { return Err(AppError::not_found("that milestone")) };
    let next = next_milestone_status(status);
    c.execute(
        "UPDATE study_milestones SET status = ?2, status_changed_at = ?3 WHERE slug = ?1",
        params![slug, next, time::now_rfc3339()],
    )?;
    Ok(next)
}

pub fn add_flight(c: &Connection, day: &str, tested: &str, broke: &str) -> AppResult<i64> {
    let day = date(day, "date")?;
    let tested = guards::require_text(tested, "what was tested", FLIGHT_TEXT_MAX)?;
    c.execute(
        "INSERT INTO study_flights(day, tested, broke) VALUES (?1, ?2, ?3)",
        params![day, tested, guards::clean_text(broke, FLIGHT_TEXT_MAX)],
    )?;
    Ok(c.last_insert_rowid())
}

pub fn delete_flight(c: &Connection, id: i64) -> AppResult<()> {
    store::touched(c.execute("DELETE FROM study_flights WHERE id = ?1", [id])?, "that flight")
}

pub fn set_build_post(c: &Connection, week: &str, posted: bool) -> AppResult<()> {
    let week = guards::week_key(week, "week")?;
    if posted {
        c.execute("INSERT OR IGNORE INTO study_build_posts(week) VALUES (?1)", [&week])?;
    } else {
        c.execute("DELETE FROM study_build_posts WHERE week = ?1", [&week])?;
    }
    Ok(())
}

/// Tick or untick one item of the applications checklist.
pub fn set_app_check(c: &Connection, key: &str, on: bool) -> AppResult<()> {
    let key = guards::require_text(key, "check key", APP_CHECK_KEY_MAX)?;
    let n = c.execute(
        "UPDATE study_app_checks SET done = ?2, done_at = CASE WHEN ?2 THEN ?3 ELSE NULL END WHERE key = ?1",
        params![key, on, time::now_rfc3339()],
    )?;
    store::touched(n, "that checklist item")
}

/// The Sunday review's four fields, nothing more.
pub struct ReviewIn<'a> {
    pub week: &'a str,
    pub worked: &'a str,
    pub didnt: &'a str,
    pub number_moved: &'a str,
    pub priority: &'a str,
}

/// Upsert by week. An all-blank week is deleted rather than stored empty.
pub fn set_review(c: &Connection, r: &ReviewIn) -> AppResult<()> {
    let week = guards::week_key(r.week, "week")?;
    let [worked, didnt, number_moved, priority] =
        [r.worked, r.didnt, r.number_moved, r.priority].map(|f| guards::clean_text(f, REVIEW_FIELD_MAX));
    if guards::is_blank_review(&[worked.as_str(), didnt.as_str(), number_moved.as_str(), priority.as_str()]) {
        c.execute("DELETE FROM study_reviews WHERE week = ?1", [&week])?;
        return Ok(());
    }
    c.execute(
        "INSERT INTO study_reviews(week, worked, didnt, number_moved, priority) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(week) DO UPDATE SET worked = excluded.worked, didnt = excluded.didnt,
           number_moved = excluded.number_moved, priority = excluded.priority,
           updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')",
        params![week, worked, didnt, number_moved, priority],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::test_conn;
    use super::*;

    fn course(c: &Connection, kind: &str) -> i64 {
        c.query_row("SELECT id FROM study_courses WHERE kind = ?1", [kind], |r| r.get(0)).unwrap()
    }

    #[test]
    fn reassessing_keeps_the_first_score_and_needs_one() {
        let c = test_conn();
        let id = add_assessment(&c, &AssessmentIn::new(course(&c, "physics"), "2026-09-01", "std", "")).unwrap();
        assert!(set_assessment_flags(&c, id, Some(true), None).is_err(), "no score yet");
        set_score(&c, id, "2").unwrap();
        set_assessment_flags(&c, id, Some(true), None).unwrap();
        set_score(&c, id, "3.5").unwrap();
        let (now, first): (String, String) = c
            .query_row("SELECT score_text, first_score_text FROM study_assessments WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!((now.as_str(), first.as_str()), ("3.5", "2"));
    }

    #[test]
    fn deleting_an_assessment_forgets_its_reminder() {
        let c = test_conn();
        let id = add_assessment(&c, &AssessmentIn::new(course(&c, "physics"), "2026-10-09", "std", "")).unwrap();
        super::super::reminders::mark_sent(&c, &format!("assessment:{id}")).unwrap();
        delete_assessment(&c, id).unwrap();
        let left: i64 = c.query_row("SELECT COUNT(*) FROM study_reminders_sent", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn assessments_need_a_course_a_date_and_a_standard() {
        let c = test_conn();
        let p = course(&c, "physics");
        assert!(add_assessment(&c, &AssessmentIn::new(999, "2026-10-06", "x", "")).is_err());
        assert!(add_assessment(&c, &AssessmentIn::new(p, "2026-02-30", "x", "")).is_err());
        assert!(add_assessment(&c, &AssessmentIn::new(p, "2026-10-06", "  ", "")).is_err());
        let long = "s".repeat(STANDARD_MAX + 10);
        let id = add_assessment(&c, &AssessmentIn::new(p, "2026-10-06", &long, "3.5/4")).unwrap();
        let (standard, num): (String, f64) =
            c.query_row("SELECT standard, score_num FROM study_assessments WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((standard.chars().count(), num), (STANDARD_MAX, 3.5));
    }

    #[test]
    fn sheet_topics_have_one_limit_and_blank_weeks_go() {
        let c = test_conn();
        let topics = "t".repeat(600);
        set_sheet(&c, "2026-W41", false, &topics).unwrap();
        let stored: String = c.query_row("SELECT miss_topics FROM study_physics_sheets", [], |r| r.get(0)).unwrap();
        assert_eq!(stored.chars().count(), 600, "a typed sheet keeps what a tutor session may write (it used to cut at 200)");
        set_sheet(&c, "2026-W41", false, "").unwrap();
        let n: i64 = c.query_row("SELECT COUNT(*) FROM study_physics_sheets", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
        assert!(set_sheet(&c, "2026-41", true, "").is_err());
    }

    #[test]
    fn sat_errors_take_only_known_domains_and_causes() {
        let c = test_conn();
        let ok = SatErrorIn { day: "2026-10-06", domain: "Algebra", cause: "careless", note: "", resolved: false };
        add_sat_error(&c, &ok).unwrap();
        assert!(add_sat_error(&c, &SatErrorIn { cause: "lazy", ..ok }).is_err());
        assert!(add_sat_error(&c, &SatErrorIn { domain: "Vibes", ..ok }).is_err());
    }

    #[test]
    fn app_checks_stamp_when_ticked_and_must_exist() {
        let c = test_conn();
        let stamp = |c: &Connection| -> Option<String> {
            c.query_row("SELECT done_at FROM study_app_checks WHERE key = 'recs'", [], |r| r.get(0)).unwrap()
        };
        set_app_check(&c, " recs ", true).unwrap();
        assert!(stamp(&c).is_some());
        set_app_check(&c, "recs", false).unwrap();
        assert!(stamp(&c).is_none(), "unticking clears the stamp");
        assert!(set_app_check(&c, "nope", true).is_err());
        assert!(set_app_check(&c, "  ", true).is_err());
    }

    #[test]
    fn calendar_entries_are_checked() {
        let e = EntryIn {
            day: "2026-10-09".into(),
            start: "09:00".into(),
            end: "08:00".into(),
            title: "Test".into(),
            kind: "test".into(),
            class_name: String::new(),
        };
        assert!(clean_entry(&e).is_err(), "end before start");
        assert!(clean_entry(&EntryIn { end: "10:00".into(), kind: "party".into(), ..e.clone() }).is_err());
        assert!(clean_entry(&EntryIn { end: "10:00".into(), ..e }).is_ok());
    }
}
