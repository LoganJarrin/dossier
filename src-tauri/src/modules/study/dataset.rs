//! A neutral, serialisable snapshot of all study data. It is Dossier's own
//! export format, and every importer (Convex export, the v1 localStorage blob)
//! converts into it so there is exactly one write path.

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::calendar::CalEvent;
use super::content::{resources, timeline, ResourceLink, TimelineRow};
use super::plan::sat;
use super::store::{self, rows};
use crate::core::error::AppResult;
use crate::core::time;

pub const FORMAT: &str = "dossier.study";
/// 2 adds first scores and tutor sessions. Version 1 files still import:
/// the missing fields read as empty.
pub const VERSION: i64 = 2;

#[derive(Serialize, Deserialize, Default, Debug, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct Dataset {
    pub format: String,
    pub version: i64,
    pub exported_at: String,
    pub days: Vec<DayRec>,
    pub calendar_events: Vec<EventRec>,
    pub sat_counts: SatCountsRec,
    pub sat_count_log: Vec<CountLogRec>,
    pub sat_errors: Vec<ErrorRec>,
    pub bluebook: Vec<BluebookRec>,
    pub courses: Vec<CourseRec>,
    pub assessments: Vec<AssessmentRec>,
    pub albert_sets: Vec<AlbertRec>,
    pub physics_sheets: Vec<SheetRec>,
    pub milestones: Vec<MilestoneRec>,
    pub build_posts: Vec<String>,
    pub flights: Vec<FlightRec>,
    pub app_checks: Vec<String>,
    pub reviews: Vec<ReviewRec>,
    pub timeline: Option<Vec<TimelineRow>>,
    pub resources: Option<Vec<ResourceLink>>,
    pub imported_calendar: Option<CalendarRec>,
    pub tutor_sessions: Vec<TutorSessionRec>,
}

#[derive(Serialize, Deserialize, Default, Debug, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct DayRec {
    pub day: String,
    pub broke: String,
    pub absent: bool,
    pub blocks: BTreeMap<String, bool>,
}

#[derive(Serialize, Deserialize, Default, Debug, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct EventRec {
    pub day: String,
    pub start: String,
    pub end: String,
    pub title: String,
    pub kind: String,
    pub class_name: String,
}

#[derive(Serialize, Deserialize, Default, Debug, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct SatCountsRec {
    pub math: i64,
    pub rw: i64,
}

#[derive(Serialize, Deserialize, Default, Debug, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct CountLogRec {
    pub day: String,
    pub section: String,
    pub delta: i64,
    pub kind: String,
}

#[derive(Serialize, Deserialize, Default, Debug, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct ErrorRec {
    pub day: String,
    pub domain: String,
    pub cause: String,
    pub note: String,
    pub resolved: bool,
}

#[derive(Serialize, Deserialize, Default, Debug, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct BluebookRec {
    pub day: String,
    pub rw: Option<i64>,
    pub math: Option<i64>,
    pub notes: String,
}

/// `key` links assessments to their course across formats (Convex `_id`, v1 id).
#[derive(Serialize, Deserialize, Default, Debug, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct CourseRec {
    pub key: String,
    pub name: String,
    pub kind: Option<String>,
    pub reassess_deadline: String,
    pub ord: i64,
    pub archived: bool,
}

#[derive(Serialize, Deserialize, Default, Debug, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct AssessmentRec {
    pub course_key: String,
    pub day: String,
    pub standard: String,
    pub score: String,
    /// The score before a reassessment.
    pub first_score: String,
    pub reassessed: bool,
    pub practiced: bool,
}

#[derive(Serialize, Deserialize, Default, Debug, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct AlbertRec {
    pub unit: String,
    pub before: bool,
    pub after: bool,
    pub ord: i64,
}

#[derive(Serialize, Deserialize, Default, Debug, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct SheetRec {
    pub week: String,
    pub done: bool,
    pub miss_topics: String,
}

#[derive(Serialize, Deserialize, Default, Debug, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct MilestoneRec {
    pub slug: String,
    pub label: String,
    pub target: String,
    pub status: i64,
    pub status_changed_at: Option<String>,
}

#[derive(Serialize, Deserialize, Default, Debug, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct FlightRec {
    pub day: String,
    pub tested: String,
    pub broke: String,
}

#[derive(Serialize, Deserialize, Default, Debug, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct ReviewRec {
    pub week: String,
    pub worked: String,
    pub didnt: String,
    pub number_moved: String,
    pub priority: String,
}

/// A logged tutor session: the pasted text, what it was parsed into, and
/// whether its history row was hidden. Its effects are in the other tables.
#[derive(Serialize, Deserialize, Default, Debug, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct TutorSessionRec {
    pub day: String,
    pub subject: String,
    pub raw: String,
    pub parsed_json: String,
    pub hidden: bool,
    pub created_at: String,
}

#[derive(Serialize, Deserialize, Default, Debug, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct CalendarRec {
    pub source: String,
    pub file_name: String,
    pub imported_on: String,
    pub timezone: String,
    pub events: Vec<CalEvent>,
}

/// Snapshot every study table.
pub fn read(c: &Connection) -> AppResult<Dataset> {
    let blocks: Vec<(String, String, bool)> =
        rows(c, "SELECT day, block_key, done FROM study_day_blocks", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    let days = rows(c, "SELECT day, broke, absent FROM study_days ORDER BY day", [], |r| {
        Ok(DayRec { day: r.get(0)?, broke: r.get(1)?, absent: r.get(2)?, blocks: BTreeMap::new() })
    })?
    .into_iter()
    .map(|d| DayRec {
        blocks: blocks.iter().filter(|(day, _, _)| *day == d.day).map(|(_, k, v)| (k.clone(), *v)).collect(),
        ..d
    })
    .collect();
    let counts = sat::counts(c)?;
    let batch = c
        .query_row("SELECT source, file_name, imported_on, timezone FROM study_import_batches ORDER BY id DESC LIMIT 1", [], |r| {
            Ok(CalendarRec { source: r.get(0)?, file_name: r.get(1)?, imported_on: r.get(2)?, timezone: r.get(3)?, events: vec![] })
        })
        .optional()?;
    let imported_calendar = match batch {
        Some(b) => Some(CalendarRec { events: store::imported_events(c, "0000-01-01", "9999-12-31")?, ..b }),
        None => None,
    };

    Ok(Dataset {
        format: FORMAT.into(),
        version: VERSION,
        exported_at: time::now_rfc3339(),
        days,
        calendar_events: rows(
            c,
            "SELECT day, start_time, end_time, title, kind, class_name FROM study_calendar_events ORDER BY day, id",
            [],
            |r| Ok(EventRec { day: r.get(0)?, start: r.get(1)?, end: r.get(2)?, title: r.get(3)?, kind: r.get(4)?, class_name: r.get(5)? }),
        )?,
        sat_counts: SatCountsRec { math: counts.math, rw: counts.rw },
        sat_count_log: rows(c, "SELECT day, section, delta, kind FROM study_sat_count_log ORDER BY id", [], |r| {
            Ok(CountLogRec { day: r.get(0)?, section: r.get(1)?, delta: r.get(2)?, kind: r.get(3)? })
        })?,
        sat_errors: rows(c, "SELECT day, domain, cause, note, resolved FROM study_sat_errors ORDER BY day, id", [], |r| {
            Ok(ErrorRec { day: r.get(0)?, domain: r.get(1)?, cause: r.get(2)?, note: r.get(3)?, resolved: r.get(4)? })
        })?,
        bluebook: rows(c, "SELECT day, rw, math, notes FROM study_bluebook_tests ORDER BY day, id", [], |r| {
            Ok(BluebookRec { day: r.get(0)?, rw: r.get(1)?, math: r.get(2)?, notes: r.get(3)? })
        })?,
        courses: rows(c, "SELECT id, name, kind, reassess_deadline, ord, archived FROM study_courses ORDER BY ord, id", [], |r| {
            Ok(CourseRec {
                key: r.get::<_, i64>(0)?.to_string(),
                name: r.get(1)?,
                kind: r.get(2)?,
                reassess_deadline: r.get(3)?,
                ord: r.get(4)?,
                archived: r.get(5)?,
            })
        })?,
        assessments: rows(
            c,
            "SELECT course_id, day, standard, score_text, first_score_text, reassessed, practiced FROM study_assessments ORDER BY day, id",
            [],
            |r| {
                Ok(AssessmentRec {
                    course_key: r.get::<_, i64>(0)?.to_string(),
                    day: r.get(1)?,
                    standard: r.get(2)?,
                    score: r.get(3)?,
                    first_score: r.get(4)?,
                    reassessed: r.get(5)?,
                    practiced: r.get(6)?,
                })
            },
        )?,
        albert_sets: rows(c, "SELECT unit, before_done, after_done, ord FROM study_albert_sets ORDER BY ord, id", [], |r| {
            Ok(AlbertRec { unit: r.get(0)?, before: r.get(1)?, after: r.get(2)?, ord: r.get(3)? })
        })?,
        physics_sheets: rows(c, "SELECT week, done, miss_topics FROM study_physics_sheets ORDER BY week", [], |r| {
            Ok(SheetRec { week: r.get(0)?, done: r.get(1)?, miss_topics: r.get(2)? })
        })?,
        milestones: rows(c, "SELECT slug, label, target, status, status_changed_at FROM study_milestones ORDER BY ord", [], |r| {
            Ok(MilestoneRec { slug: r.get(0)?, label: r.get(1)?, target: r.get(2)?, status: r.get(3)?, status_changed_at: r.get(4)? })
        })?,
        build_posts: rows(c, "SELECT week FROM study_build_posts ORDER BY week", [], |r| r.get(0))?,
        flights: rows(c, "SELECT day, tested, broke FROM study_flights ORDER BY day, id", [], |r| {
            Ok(FlightRec { day: r.get(0)?, tested: r.get(1)?, broke: r.get(2)? })
        })?,
        app_checks: rows(c, "SELECT key FROM study_app_checks WHERE done = 1 ORDER BY ord", [], |r| r.get(0))?,
        reviews: rows(c, "SELECT week, worked, didnt, number_moved, priority FROM study_reviews ORDER BY week", [], |r| {
            Ok(ReviewRec { week: r.get(0)?, worked: r.get(1)?, didnt: r.get(2)?, number_moved: r.get(3)?, priority: r.get(4)? })
        })?,
        timeline: Some(timeline(c, "", None)?),
        resources: Some(resources(c)?),
        imported_calendar,
        tutor_sessions: rows(
            c,
            "SELECT day, subject, raw, parsed_json, hidden, created_at FROM study_tutor_sessions ORDER BY created_at, id",
            [],
            |r| {
                Ok(TutorSessionRec {
                    day: r.get(0)?,
                    subject: r.get(1)?,
                    raw: r.get(2)?,
                    parsed_json: r.get(3)?,
                    hidden: r.get(4)?,
                    created_at: r.get(5)?,
                })
            },
        )?,
    })
}
