//! The merged calendar: imported school events, own events and assessments,
//! day by day; and where a hand-written entry is filed.

use chrono::NaiveDate;
use rusqlite::{params, Connection};
use serde::Serialize;

use super::calendar::{self, CalItem, Route};
use super::plan::assessments;
use super::write::{self, AssessmentIn, EntryIn};
use super::{school_source, store};
use crate::core::day;
use crate::core::error::AppResult;

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DayItems {
    pub day: String,
    pub items: Vec<CalItem>,
    pub absent: bool,
    /// The all-day "Office" marker from the school calendar.
    pub office: bool,
    pub school: bool,
}

fn own_events(c: &Connection, from: &str, to: &str) -> AppResult<Vec<(String, CalItem)>> {
    store::rows(
        c,
        "SELECT id, day, start_time, end_time, title, kind, class_name FROM study_calendar_events
         WHERE day BETWEEN ?1 AND ?2",
        params![from, to],
        |r| {
            let id: i64 = r.get(0)?;
            let kind: String = r.get(5)?;
            Ok((
                r.get(1)?,
                CalItem {
                    key: format!("m{id}"),
                    source: "mine",
                    start: r.get(2)?,
                    end: r.get(3)?,
                    title: r.get(4)?,
                    detail: r.get(6)?,
                    test: kind == "test",
                    event_id: Some(id),
                    assessment_id: None,
                },
            ))
        },
    )
}

fn assessment_item(a: assessments::Assessment) -> (String, CalItem) {
    let item = CalItem {
        key: format!("a{}", a.id),
        source: "assessment",
        start: String::new(),
        end: String::new(),
        title: a.standard,
        detail: a.course,
        test: true,
        event_id: None,
        assessment_id: Some(a.id),
    };
    (a.day, item)
}

/// Every day in `[from, to]` with its merged, sorted items.
pub fn day_items(c: &Connection, from: NaiveDate, to: NaiveDate) -> AppResult<Vec<DayItems>> {
    let (f, t) = (day::fmt(from), day::fmt(to));
    let imported = school_source::events(c, &f, &t)?;
    let mine = own_events(c, &f, &t)?;
    let tests: Vec<(String, CalItem)> = assessments::between(c, &f, &t)?.into_iter().map(assessment_item).collect();
    let absent: Vec<String> =
        store::rows(c, "SELECT day FROM study_days WHERE absent = 1 AND day BETWEEN ?1 AND ?2", params![f, t], |r| r.get(0))?;

    let span = day::days_between(from, to);
    Ok((0..=span)
        .map(|i| {
            let day = day::fmt(day::shift(from, i));
            let on_day = store::events_on(&imported, &day);
            let mut items = calendar::google_items(&day, &on_day);
            items.extend(mine.iter().chain(tests.iter()).filter(|(d, _)| *d == day).map(|(_, it)| it.clone()));
            calendar::sort_items(&mut items);
            DayItems {
                absent: absent.contains(&day),
                office: on_day.iter().any(calendar::is_office_marker),
                school: calendar::is_school_day(&on_day),
                items,
                day,
            }
        })
        .collect())
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AddResult {
    /// "assessment" when a test was filed under a tracked course, else "event".
    pub stored_as: &'static str,
    pub course: Option<String>,
}

/// A test for a tracked course becomes that course's assessment, so one real
/// test is one record and it shows on Courses too. Anything else is an event.
pub fn add_entry(c: &Connection, entry: &EntryIn) -> AppResult<AddResult> {
    let e = write::clean_entry(entry)?;
    let courses: Vec<(i64, Option<String>)> =
        store::rows(c, "SELECT id, kind FROM study_courses WHERE archived = 0 ORDER BY ord, id", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    match calendar::route_entry(&e.kind, &e.class_name, &courses) {
        Route::Assessment(course_id) => {
            write::add_assessment(c, &AssessmentIn::new(course_id, &e.day, &e.title, ""))?;
            let name: String = c.query_row("SELECT name FROM study_courses WHERE id = ?1", [course_id], |r| r.get(0))?;
            Ok(AddResult { stored_as: "assessment", course: Some(name) })
        }
        Route::Event => {
            write::add_calendar_event(c, &e)?;
            Ok(AddResult { stored_as: "event", course: None })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_conn;
    use super::*;

    fn entry(kind: &str, class: &str) -> EntryIn {
        EntryIn {
            day: "2026-10-09".into(),
            start: String::new(),
            end: String::new(),
            title: "Unit 2 test".into(),
            kind: kind.into(),
            class_name: class.into(),
        }
    }

    #[test]
    fn tests_route_to_assessments_and_merge_into_the_day() {
        let c = test_conn();
        let r = add_entry(&c, &entry("test", "Calculus (1)")).unwrap();
        assert_eq!((r.stored_as, r.course.as_deref()), ("assessment", Some("Calculus")));
        let r = add_entry(&c, &entry("event", "Calculus (1)")).unwrap();
        assert_eq!(r.stored_as, "event");
        let day = day::parse("2026-10-09").unwrap();
        let rows = day_items(&c, day, day).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].items.len(), 2);
        assert!(rows[0].items.iter().any(|i| i.source == "assessment" && i.detail == "Calculus"));
    }

    #[test]
    fn imported_events_show_with_office_flag() {
        let mut c = test_conn();
        let ev = |s: &str, t: &str| super::super::calendar::CalEvent {
            day: "2026-10-06".into(),
            start: s.into(),
            end: if s.is_empty() { String::new() } else { "09:05".into() },
            title: t.into(),
            location: String::new(),
        };
        store::store_batch(&mut c, "ics", "x.ics", "2026-10-01", "Asia/Jakarta", &[ev("", "Office"), ev("07:45", "English 11 (1)")])
            .unwrap();
        let day = day::parse("2026-10-06").unwrap();
        let rows = day_items(&c, day, day::shift(day, 1)).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows[0].office && rows[0].school);
        assert_eq!(rows[0].items.len(), 1);
        assert!(!rows[1].school);
        let status = store::import_status(&c, day::parse("2026-10-07").unwrap()).unwrap().unwrap();
        assert!(status.stale);
    }
}
