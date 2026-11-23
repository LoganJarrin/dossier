//! Tracked assessments in a window of days. Archived courses are off the plan,
//! so their assessments are left out here.

use rusqlite::{params, Connection};

use super::super::store;
use crate::core::error::AppResult;

#[derive(Debug, Clone, PartialEq)]
pub struct Assessment {
    pub id: i64,
    pub course_id: i64,
    pub course: String,
    pub day: String,
    pub standard: String,
    pub score: String,
    pub score_num: Option<f64>,
    pub reassessed: bool,
    pub practiced: bool,
}

/// Assessments of active courses in `[from, to]` (`YYYY-MM-DD`), by day then id.
pub fn between(c: &Connection, from: &str, to: &str) -> AppResult<Vec<Assessment>> {
    store::rows(
        c,
        "SELECT a.id, a.course_id, c.name, a.day, a.standard, a.score_text, a.score_num, a.reassessed, a.practiced
         FROM study_assessments a JOIN study_courses c ON c.id = a.course_id
         WHERE c.archived = 0 AND a.day BETWEEN ?1 AND ?2 ORDER BY a.day, a.id",
        params![from, to],
        |r| {
            Ok(Assessment {
                id: r.get(0)?,
                course_id: r.get(1)?,
                course: r.get(2)?,
                day: r.get(3)?,
                standard: r.get(4)?,
                score: r.get(5)?,
                score_num: r.get(6)?,
                reassessed: r.get(7)?,
                practiced: r.get(8)?,
            })
        },
    )
}

/// A test written into the calendar by hand that is not filed under a course.
#[derive(Debug, Clone, PartialEq)]
pub struct CalendarTest {
    pub day: String,
    pub title: String,
    pub class_name: String,
}

/// Hand-written tests in `[from, to]`, by day then title.
pub fn calendar_tests_between(c: &Connection, from: &str, to: &str) -> AppResult<Vec<CalendarTest>> {
    store::rows(
        c,
        "SELECT day, title, class_name FROM study_calendar_events
         WHERE kind = 'test' AND day BETWEEN ?1 AND ?2 ORDER BY day, title, id",
        params![from, to],
        |r| Ok(CalendarTest { day: r.get(0)?, title: r.get(1)?, class_name: r.get(2)? }),
    )
}

#[cfg(test)]
mod tests {
    use super::super::super::test_conn;
    use super::*;

    #[test]
    fn window_skips_archived_courses() {
        let c = test_conn();
        c.execute_batch(
            "INSERT INTO study_assessments(course_id, day, standard) SELECT id, '2026-10-09', 'Unit 2' FROM study_courses WHERE kind = 'precalc';
             INSERT INTO study_assessments(course_id, day, standard) SELECT id, '2026-10-08', 'Old' FROM study_courses WHERE kind = 'physics';
             UPDATE study_courses SET archived = 1 WHERE kind = 'physics';",
        )
        .unwrap();
        let hits = between(&c, "2026-10-01", "2026-10-31").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].standard.as_str(), hits[0].course.as_str()), ("Unit 2", "Calculus"));
        assert!(between(&c, "2026-10-10", "2026-10-31").unwrap().is_empty());
    }
}
