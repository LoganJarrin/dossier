//! Standards-based courses. Nothing averages anything: evidence is stored as is
//! and rendered by recency, and the trajectory is a direction, not a grade.
//! Their writes are `cmd_edit::CourseOp`.

use chrono::NaiveDate;
use rusqlite::Connection;
use serde::Serialize;
use tauri::State;

use super::calendar::{self, Summative};
use super::domain::UPCOMING_WINDOW_DAYS;
use super::practice::{practice_view, PracticeView};
use super::stats::{self, Trajectory};
use super::{guards, school_source, store};
use crate::core::day;
use crate::core::error::AppResult;
use crate::core::AppState;

#[derive(Serialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AssessmentView {
    pub id: i64,
    pub course_id: i64,
    pub day: String,
    pub standard: String,
    pub score: String,
    pub score_num: Option<f64>,
    pub reassessed: bool,
    pub practiced: bool,
    pub opacity: f64,
    pub in_days: i64,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CourseView {
    pub id: i64,
    pub name: String,
    pub kind: Option<String>,
    pub reassess_deadline: String,
    pub deadline_in_days: Option<i64>,
    pub archived: bool,
    pub trajectory: Option<Trajectory>,
    /// Numeric scores oldest first, for the sparkline.
    pub scores: Vec<f64>,
    /// Newest first.
    pub assessments: Vec<AssessmentView>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Upcoming {
    pub course_name: String,
    #[serde(flatten)]
    pub assessment: AssessmentView,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Untracked {
    #[serde(flatten)]
    pub summative: Summative,
    /// The course a click would file it under.
    pub course_id: Option<i64>,
    pub course_name: Option<String>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CoursesView {
    pub courses: Vec<CourseView>,
    pub upcoming: Vec<Upcoming>,
    pub untracked: Vec<Untracked>,
    pub practice: PracticeView,
    pub window_days: i64,
}

pub fn courses_view(c: &Connection, today: NaiveDate) -> AppResult<CoursesView> {
    let all: Vec<AssessmentView> = store::rows(
        c,
        "SELECT id, course_id, day, standard, score_text, score_num, reassessed, practiced
         FROM study_assessments ORDER BY day, id",
        [],
        |r| {
            let day: String = r.get(2)?;
            let parsed = day::parse(&day).unwrap_or(today);
            Ok(AssessmentView {
                id: r.get(0)?,
                course_id: r.get(1)?,
                standard: r.get(3)?,
                score: r.get(4)?,
                score_num: r.get(5)?,
                reassessed: r.get(6)?,
                practiced: r.get(7)?,
                opacity: stats::recency_opacity(parsed, today),
                in_days: day::days_between(today, parsed),
                day,
            })
        },
    )?;
    let courses: Vec<CourseView> = store::rows(
        c,
        "SELECT id, name, kind, reassess_deadline, archived FROM study_courses ORDER BY archived, ord, id",
        [],
        |r| {
            let deadline: String = r.get(3)?;
            Ok(CourseView {
                id: r.get(0)?,
                name: r.get(1)?,
                kind: r.get(2)?,
                deadline_in_days: day::parse(&deadline).map(|d| day::days_between(today, d)),
                reassess_deadline: deadline,
                archived: r.get(4)?,
                trajectory: None,
                scores: Vec::new(),
                assessments: Vec::new(),
            })
        },
    )?
    .into_iter()
    .map(|course| {
        let mine: Vec<&AssessmentView> = all.iter().filter(|a| a.course_id == course.id).collect();
        let scores: Vec<f64> = mine.iter().filter_map(|a| a.score_num).collect();
        CourseView {
            trajectory: stats::trajectory(&scores),
            scores,
            assessments: mine.into_iter().rev().cloned().collect(),
            ..course
        }
    })
    .collect();

    let mut upcoming: Vec<Upcoming> = courses
        .iter()
        .filter(|c| !c.archived)
        .flat_map(|c| c.assessments.iter().map(move |a| (c, a)))
        .filter(|(_, a)| (0..=UPCOMING_WINDOW_DAYS).contains(&a.in_days))
        .map(|(c, a)| Upcoming { course_name: c.name.clone(), assessment: a.clone() })
        .collect();
    upcoming.sort_by(|a, b| a.assessment.day.cmp(&b.assessment.day));

    let to = day::fmt(day::shift(today, UPCOMING_WINDOW_DAYS));
    let events = school_source::events(c, &day::fmt(today), &to)?;
    let untracked = calendar::upcoming_summatives(&events, today, UPCOMING_WINDOW_DAYS)
        .into_iter()
        .filter(|s| {
            !courses.iter().any(|c| {
                s.kind.is_some() && c.kind.as_deref() == s.kind && c.assessments.iter().any(|a| a.day == s.day)
            })
        })
        .map(|s| {
            let target = courses.iter().find(|c| !c.archived && s.kind.is_some() && c.kind.as_deref() == s.kind);
            Untracked { course_id: target.map(|c| c.id), course_name: target.map(|c| c.name.clone()), summative: s }
        })
        .collect();

    Ok(CoursesView { courses, upcoming, untracked, practice: practice_view(c, today)?, window_days: UPCOMING_WINDOW_DAYS })
}

#[tauri::command]
#[specta::specta]
pub async fn study_courses(state: State<'_, AppState>, today: String) -> AppResult<CoursesView> {
    let d = guards::day(&today, "today")?;
    state.db.call(move |c| courses_view(c, d)).await
}

#[cfg(test)]
mod tests {
    use super::super::calendar::CalEvent;
    use super::super::test_conn;
    use super::super::write::{self, AssessmentIn};
    use super::*;

    fn course(c: &Connection, kind: &str) -> i64 {
        c.query_row("SELECT id FROM study_courses WHERE kind = ?1", [kind], |r| r.get(0)).unwrap()
    }

    #[test]
    fn trajectory_recency_upcoming_and_untracked() {
        let mut c = test_conn();
        let today = day::parse("2026-10-06").unwrap();
        let p = course(&c, "physics");
        for (day, score) in [("2026-08-01", "2"), ("2026-09-01", "3"), ("2026-09-20", "3.5/4"), ("2026-10-10", "")] {
            write::add_assessment(&c, &AssessmentIn::new(p, day, "std", score)).unwrap();
        }
        let ev = CalEvent {
            day: "2026-10-12".into(),
            start: String::new(),
            end: String::new(),
            title: "History Summative".into(),
            location: String::new(),
        };
        let tracked = CalEvent { day: "2026-10-10".into(), title: "Physics Test".into(), ..ev.clone() };
        store::store_batch(&mut c, "ics", "a.ics", "2026-10-01", "UTC", &[ev, tracked]).unwrap();

        let v = courses_view(&c, today).unwrap();
        let phys = v.courses.iter().find(|x| x.id == p).unwrap();
        assert_eq!(phys.scores, vec![2.0, 3.0, 3.5]);
        assert_eq!(phys.trajectory, Some(Trajectory::Improving));
        assert_eq!(phys.assessments[0].day, "2026-10-10");
        assert_eq!(phys.assessments.last().unwrap().opacity, 0.52);
        assert_eq!(v.upcoming.len(), 1);
        assert_eq!(v.untracked.len(), 1, "the physics test is already tracked");
        assert_eq!(v.untracked[0].course_name.as_deref(), Some("History"));
    }
}
