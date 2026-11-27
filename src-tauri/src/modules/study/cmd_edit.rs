//! Every change the webview makes to study records: one command per group of
//! records, each taking an op (as `workouts_program_edit` does). An arm hands
//! its fields to `write`, `plan` or `content`, which validate them.
//! `study_calendar_add` stays in `cmd_calendar.rs`, because the calendar page
//! shows where the entry was filed.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::State;

use super::content::{self, ResourceLink, TimelineRow};
use super::plan::sat::{self, Bump};
use super::vocab::SatSection;
use super::write::{self, AssessmentIn, CourseIn, ReviewIn, SatErrorIn};
use super::{gcal_sync, guards, plan};
use crate::core::day;
use crate::core::error::AppResult;
use crate::core::AppState;

/// One bump adds or takes off at most this many questions.
const BUMP_MAX: i64 = 1000;

/// What an edit reports back. Most ops have nothing to report.
#[derive(Debug, PartialEq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum Edited {
    Done,
    /// The row an add or a save wrote.
    Saved { id: i64 },
    /// The questions actually added, with the count kept at or above zero.
    Bumped { applied: i64 },
    /// The bump an undo took back; none when there was nothing to undo.
    Undone { bump: Option<Bump> },
    /// The milestone's new status.
    Cycled { status: i64 },
}

fn nothing(_: ()) -> Edited {
    Edited::Done
}

fn row(id: i64) -> Edited {
    Edited::Saved { id }
}

/// One day's ticks, note and absence, and removing a hand-written calendar entry.
#[derive(Deserialize, specta::Type)]
#[serde(tag = "op", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum DayOp {
    SetBlock { day: String, key: String, done: bool },
    /// The day's "what broke" note.
    SetBroke { day: String, broke: String },
    /// Missed school. A missed day changes nothing else: it renders like any other.
    SetAbsent { day: String, absent: bool },
    RemoveEvent { id: i64 },
}

impl DayOp {
    pub fn apply(self, c: &Connection) -> AppResult<()> {
        match self {
            DayOp::SetBlock { day, key, done } => {
                let date = guards::day(&day, "day")?;
                let key = guards::require_text(&key, "block key", write::BLOCK_KEY_MAX)?;
                plan::tick(c, date, &key, done)
            }
            DayOp::SetBroke { day, broke } => write::set_day_note(c, &day, &broke),
            DayOp::SetAbsent { day, absent } => write::set_absent(c, &day, absent),
            DayOp::RemoveEvent { id } => write::delete_calendar_event(c, id),
        }
    }
}

/// The question ledger, the error log and Bluebook tests.
#[derive(Deserialize, specta::Type)]
#[serde(tag = "op", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum SatOp {
    Bump { day: String, section: SatSection, delta: f64 },
    /// Take back the most recent bump made in the app.
    Undo,
    LogError { day: String, domain: String, cause: String, note: Option<String> },
    UpdateError { id: i64, note: String, resolved: bool },
    DeleteError { id: i64 },
    LogBluebook { day: String, rw: Option<f64>, math: Option<f64>, notes: String },
    DeleteBluebook { id: i64 },
}

impl SatOp {
    pub fn apply(self, c: &mut Connection) -> AppResult<Edited> {
        match self {
            SatOp::Bump { day, section, delta } => {
                let day = day::fmt(guards::day(&day, "day")?);
                let applied = sat::bump(c, &day, section, guards::clamp_int(delta, -BUMP_MAX, BUMP_MAX))?;
                Ok(Edited::Bumped { applied })
            }
            SatOp::Undo => Ok(Edited::Undone { bump: sat::undo(c)? }),
            SatOp::LogError { day, domain, cause, note } => {
                let note = note.unwrap_or_default();
                let miss = SatErrorIn { day: &day, domain: &domain, cause: &cause, note: &note, resolved: false };
                write::add_sat_error(c, &miss).map(row)
            }
            SatOp::UpdateError { id, note, resolved } => write::update_sat_error(c, id, &note, resolved).map(nothing),
            SatOp::DeleteError { id } => write::delete_sat_error(c, id).map(nothing),
            SatOp::LogBluebook { day, rw, math, notes } => write::add_bluebook(c, &day, rw, math, &notes).map(|_| Edited::Done),
            SatOp::DeleteBluebook { id } => write::delete_bluebook(c, id).map(nothing),
        }
    }
}

/// Courses, their assessments, and the two practice loops shown with them.
#[derive(Deserialize, specta::Type)]
#[serde(tag = "op", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum CourseOp {
    Add { name: String },
    /// An empty date clears the deadline.
    SetDeadline { id: i64, date: String },
    /// Archiving keeps the evidence but takes the course off Today, upcoming and reminders.
    Archive { id: i64, archived: bool },
    Delete { id: i64 },
    AddAssessment { course_id: i64, day: String, standard: String, score: String },
    SetScore { id: i64, score: String },
    /// Omitted flags are left alone, so the two toggles never clobber each other.
    SetAssessmentFlags { id: i64, reassessed: Option<bool>, practiced: Option<bool> },
    DeleteAssessment { id: i64 },
    AddAlbert { unit: String },
    /// Omitted flags are left alone.
    SetAlbertFlags { id: i64, before: Option<bool>, after: Option<bool> },
    DeleteAlbert { id: i64 },
    /// The week's Physics sheet.
    SetSheet { week: String, done: bool, miss_topics: String },
}

impl CourseOp {
    pub fn apply(self, c: &Connection) -> AppResult<Edited> {
        match self {
            CourseOp::Add { name } => {
                let course = CourseIn { name: &name, kind: None, reassess_deadline: "", ord: None, archived: false };
                write::add_course(c, &course).map(row)
            }
            CourseOp::SetDeadline { id, date } => write::set_course_deadline(c, id, &date).map(nothing),
            CourseOp::Archive { id, archived } => write::set_course_archived(c, id, archived).map(nothing),
            CourseOp::Delete { id } => write::delete_course(c, id).map(nothing),
            CourseOp::AddAssessment { course_id, day, standard, score } => {
                write::add_assessment(c, &AssessmentIn::new(course_id, &day, &standard, &score)).map(row)
            }
            CourseOp::SetScore { id, score } => write::set_score(c, id, &score).map(nothing),
            CourseOp::SetAssessmentFlags { id, reassessed, practiced } => {
                write::set_assessment_flags(c, id, reassessed, practiced).map(nothing)
            }
            CourseOp::DeleteAssessment { id } => write::delete_assessment(c, id).map(nothing),
            CourseOp::AddAlbert { unit } => write::add_albert(c, &unit, None, false, false).map(row),
            CourseOp::SetAlbertFlags { id, before, after } => write::set_albert_flags(c, id, before, after).map(nothing),
            CourseOp::DeleteAlbert { id } => write::delete_albert(c, id).map(nothing),
            CourseOp::SetSheet { week, done, miss_topics } => write::set_sheet(c, &week, done, &miss_topics).map(nothing),
        }
    }
}

/// Build milestones, the weekly build post, flights, the applications
/// checklist and the Sunday review.
#[derive(Deserialize, specta::Type)]
#[serde(tag = "op", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum ProgressOp {
    /// not started → active → done → not started.
    CycleMilestone { slug: String },
    SetBuildPost { week: String, posted: bool },
    LogFlight { day: String, tested: String, broke: String },
    DeleteFlight { id: i64 },
    SetAppCheck { key: String, on: bool },
    SetReview { week: String, worked: String, didnt: String, number_moved: String, priority: String },
}

impl ProgressOp {
    pub fn apply(self, c: &Connection) -> AppResult<Edited> {
        match self {
            ProgressOp::CycleMilestone { slug } => write::cycle_milestone(c, &slug).map(|status| Edited::Cycled { status }),
            ProgressOp::SetBuildPost { week, posted } => write::set_build_post(c, &week, posted).map(nothing),
            ProgressOp::LogFlight { day, tested, broke } => write::add_flight(c, &day, &tested, &broke).map(|_| Edited::Done),
            ProgressOp::DeleteFlight { id } => write::delete_flight(c, id).map(nothing),
            ProgressOp::SetAppCheck { key, on } => write::set_app_check(c, &key, on).map(nothing),
            ProgressOp::SetReview { week, worked, didnt, number_moved, priority } => {
                let review = ReviewIn { week: &week, worked: &worked, didnt: &didnt, number_moved: &number_moved, priority: &priority };
                write::set_review(c, &review).map(nothing)
            }
        }
    }
}

/// The editable plan content: timeline rows and resource links.
#[derive(Deserialize, specta::Type)]
#[serde(tag = "op", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum ContentOp {
    /// Insert when `item.id` is 0, otherwise update that row.
    SaveTimeline { item: TimelineRow },
    DeleteTimeline { id: i64 },
    /// Insert when `link.id` is 0, otherwise update that row.
    SaveResource { link: ResourceLink },
    DeleteResource { id: i64 },
}

impl ContentOp {
    pub fn apply(self, c: &Connection) -> AppResult<Edited> {
        match self {
            ContentOp::SaveTimeline { item } => content::save_timeline(c, &item).map(row),
            ContentOp::DeleteTimeline { id } => content::delete_timeline(c, id).map(nothing),
            ContentOp::SaveResource { link } => content::save_resource(c, &link).map(row),
            ContentOp::DeleteResource { id } => content::delete_resource(c, id).map(nothing),
        }
    }
}

#[tauri::command]
#[specta::specta]
pub async fn study_day_edit(state: State<'_, AppState>, op: DayOp) -> AppResult<()> {
    // Ticked blocks show as "✓ …" on Google Calendar when that is turned on.
    let resync = matches!(op, DayOp::SetBlock { .. });
    state.db.call(move |c| op.apply(c)).await?;
    if resync {
        gcal_sync::request(&state.db);
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn study_sat_edit(state: State<'_, AppState>, op: SatOp) -> AppResult<Edited> {
    state.db.call(move |c| op.apply(c)).await
}

#[tauri::command]
#[specta::specta]
pub async fn study_course_edit(state: State<'_, AppState>, op: CourseOp) -> AppResult<Edited> {
    state.db.call(move |c| op.apply(c)).await
}

#[tauri::command]
#[specta::specta]
pub async fn study_progress_edit(state: State<'_, AppState>, op: ProgressOp) -> AppResult<Edited> {
    state.db.call(move |c| op.apply(c)).await
}

#[tauri::command]
#[specta::specta]
pub async fn study_content_edit(state: State<'_, AppState>, op: ContentOp) -> AppResult<Edited> {
    state.db.call(move |c| op.apply(c)).await
}

#[cfg(test)]
mod tests {
    use serde::de::DeserializeOwned;
    use serde_json::{json, Value};

    use super::super::test_conn;
    use super::*;

    fn op<T: DeserializeOwned>(v: Value) -> T {
        serde_json::from_value(v).unwrap()
    }

    fn saved(e: Edited) -> i64 {
        match e {
            Edited::Saved { id } => id,
            other => panic!("expected a saved row, got {other:?}"),
        }
    }

    /// The shapes `src/modules/study/api.ts` sends.
    #[test]
    fn ops_read_snake_case_tags_and_camel_case_fields() {
        assert!(matches!(
            op::<DayOp>(json!({ "op": "set_block", "day": "2026-10-06", "key": "e", "done": true })),
            DayOp::SetBlock { done: true, .. }
        ));
        assert!(matches!(op::<DayOp>(json!({ "op": "remove_event", "id": 4 })), DayOp::RemoveEvent { id: 4 }));
        assert!(matches!(op::<SatOp>(json!({ "op": "undo" })), SatOp::Undo));
        assert!(matches!(
            op::<SatOp>(json!({ "op": "bump", "day": "2026-10-06", "section": "rw", "delta": 10 })),
            SatOp::Bump { section: SatSection::Rw, .. }
        ));
        assert!(matches!(
            op::<SatOp>(json!({ "op": "log_error", "day": "2026-10-06", "domain": "Algebra", "cause": "careless" })),
            SatOp::LogError { note: None, .. }
        ));
        assert!(matches!(
            op::<SatOp>(json!({ "op": "log_bluebook", "day": "2026-10-06", "rw": null, "math": 700, "notes": "" })),
            SatOp::LogBluebook { rw: None, math: Some(_), .. }
        ));
        assert!(matches!(
            op::<CourseOp>(json!({ "op": "add_assessment", "courseId": 3, "day": "2026-10-06", "standard": "s", "score": "" })),
            CourseOp::AddAssessment { course_id: 3, .. }
        ));
        assert!(matches!(
            op::<CourseOp>(json!({ "op": "set_assessment_flags", "id": 1, "practiced": true })),
            CourseOp::SetAssessmentFlags { reassessed: None, practiced: Some(true), .. }
        ));
        assert!(matches!(
            op::<CourseOp>(json!({ "op": "set_sheet", "week": "2026-W41", "done": true, "missTopics": "energy" })),
            CourseOp::SetSheet { done: true, .. }
        ));
        assert!(matches!(
            op::<ProgressOp>(json!({ "op": "set_review", "week": "2026-W41", "worked": "", "didnt": "", "numberMoved": "", "priority": "" })),
            ProgressOp::SetReview { .. }
        ));
        assert!(matches!(
            op::<ContentOp>(json!({ "op": "save_timeline", "item": { "list": "sat", "whenLabel": "Oct", "what": "Test day" } })),
            ContentOp::SaveTimeline { .. }
        ));
        assert!(serde_json::from_value::<DayOp>(json!({ "op": "set_absent", "day": "2026-10-06" })).is_err(), "a missing field");
        assert!(serde_json::from_value::<DayOp>(json!({ "op": "bump" })).is_err(), "another group's op");
        assert_eq!(serde_json::to_value(Edited::Saved { id: 7 }).unwrap(), json!({ "kind": "saved", "id": 7 }));
        assert_eq!(serde_json::to_value(Edited::Done).unwrap(), json!({ "kind": "done" }));
    }

    #[test]
    fn day_ops_tick_note_and_refuse_bad_input() {
        let c = test_conn();
        let day = || "2026-10-06".to_string();
        DayOp::SetBlock { day: day(), key: " e ".into(), done: true }.apply(&c).unwrap();
        DayOp::SetBroke { day: day(), broke: " slept late ".into() }.apply(&c).unwrap();
        DayOp::SetAbsent { day: day(), absent: true }.apply(&c).unwrap();
        let (broke, absent): (String, bool) =
            c.query_row("SELECT broke, absent FROM study_days WHERE day = '2026-10-06'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        let ticked: String = c.query_row("SELECT block_key FROM study_day_blocks WHERE day = '2026-10-06'", [], |r| r.get(0)).unwrap();
        assert_eq!((broke.as_str(), absent, ticked.as_str()), ("slept late", true, "e"));
        assert!(DayOp::SetBlock { day: day(), key: "  ".into(), done: true }.apply(&c).is_err(), "a blank block key");
        assert!(DayOp::SetBlock { day: "2026-02-30".into(), key: "e".into(), done: true }.apply(&c).is_err());
        assert!(DayOp::RemoveEvent { id: 999 }.apply(&c).is_err(), "no such event");
    }

    #[test]
    fn sat_ops_clamp_a_bump_and_report_what_they_did() {
        let mut c = test_conn();
        let bump = |c: &mut Connection, delta: f64| {
            SatOp::Bump { day: "2026-10-06".into(), section: SatSection::Math, delta }.apply(c).unwrap()
        };
        assert_eq!(bump(&mut c, 40.0), Edited::Bumped { applied: 40 });
        assert_eq!(bump(&mut c, 5000.0), Edited::Bumped { applied: 1000 }, "one bump is at most 1000 questions");
        assert_eq!(bump(&mut c, -5000.0), Edited::Bumped { applied: -1000 });
        assert_eq!(
            SatOp::Undo.apply(&mut c).unwrap(),
            Edited::Undone { bump: Some(Bump { section: SatSection::Math, delta: -1000 }) }
        );
        assert!(SatOp::Bump { day: "2026-02-30".into(), section: SatSection::Math, delta: 1.0 }.apply(&mut c).is_err());

        let miss = SatOp::LogError { day: "2026-10-06".into(), domain: "Algebra".into(), cause: "careless".into(), note: None };
        let id = saved(miss.apply(&mut c).unwrap());
        assert_eq!(SatOp::UpdateError { id, note: "sign slip".into(), resolved: true }.apply(&mut c).unwrap(), Edited::Done);
        let (note, resolved): (String, bool) =
            c.query_row("SELECT note, resolved FROM study_sat_errors WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((note.as_str(), resolved), ("sign slip", true));
        let test = SatOp::LogBluebook { day: "2026-10-06".into(), rw: Some(650.0), math: Some(900.0), notes: String::new() };
        assert!(test.apply(&mut c).is_err(), "a section score above 800");
        assert!(SatOp::DeleteBluebook { id: 999 }.apply(&mut c).is_err());
    }

    #[test]
    fn course_ops_report_the_row_an_add_wrote() {
        let c = test_conn();
        let course = saved(CourseOp::Add { name: " Art ".into() }.apply(&c).unwrap());
        let name: String = c.query_row("SELECT name FROM study_courses WHERE id = ?1", [course], |r| r.get(0)).unwrap();
        assert_eq!(name, "Art");
        let add = CourseOp::AddAssessment { course_id: course, day: "2026-10-09".into(), standard: "Unit 1".into(), score: String::new() };
        let test = saved(add.apply(&c).unwrap());
        assert!(CourseOp::SetAssessmentFlags { id: test, reassessed: Some(true), practiced: None }.apply(&c).is_err(), "no score yet");
        assert_eq!(CourseOp::SetScore { id: test, score: "3".into() }.apply(&c).unwrap(), Edited::Done);
        CourseOp::SetAssessmentFlags { id: test, reassessed: Some(true), practiced: None }.apply(&c).unwrap();
        let unit = saved(CourseOp::AddAlbert { unit: "Unit 9".into() }.apply(&c).unwrap());
        CourseOp::SetAlbertFlags { id: unit, before: None, after: Some(true) }.apply(&c).unwrap();
        let (before, after): (bool, bool) =
            c.query_row("SELECT before_done, after_done FROM study_albert_sets WHERE id = ?1", [unit], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((before, after), (false, true));
        assert!(CourseOp::SetSheet { week: "2026-41".into(), done: true, miss_topics: String::new() }.apply(&c).is_err());
        assert!(CourseOp::Delete { id: 999 }.apply(&c).is_err());
    }

    #[test]
    fn progress_and_content_ops_reach_their_writes() {
        let c = test_conn();
        assert_eq!(ProgressOp::CycleMilestone { slug: "m1".into() }.apply(&c).unwrap(), Edited::Cycled { status: 1 });
        assert_eq!(ProgressOp::SetAppCheck { key: "recs".into(), on: true }.apply(&c).unwrap(), Edited::Done);
        let flight = ProgressOp::LogFlight { day: "2026-10-06".into(), tested: "hover".into(), broke: String::new() };
        assert_eq!(flight.apply(&c).unwrap(), Edited::Done);
        let review = ProgressOp::SetReview {
            week: "2026-W41".into(),
            worked: "tutorial".into(),
            didnt: String::new(),
            number_moved: String::new(),
            priority: String::new(),
        };
        review.apply(&c).unwrap();
        let worked: String = c.query_row("SELECT worked FROM study_reviews WHERE week = '2026-W41'", [], |r| r.get(0)).unwrap();
        assert_eq!(worked, "tutorial");

        let item: TimelineRow = op(json!({ "list": "sat", "whenLabel": "Oct", "what": "Test day" }));
        let id = saved(ContentOp::SaveTimeline { item: item.clone() }.apply(&c).unwrap());
        let again = ContentOp::SaveTimeline { item: TimelineRow { id, what: "Moved".into(), ..item } };
        assert_eq!(again.apply(&c).unwrap(), Edited::Saved { id }, "a save of an existing row reports the same row");
        assert_eq!(ContentOp::DeleteTimeline { id }.apply(&c).unwrap(), Edited::Done);
        assert!(ContentOp::DeleteResource { id: 999_999 }.apply(&c).is_err());
    }
}
