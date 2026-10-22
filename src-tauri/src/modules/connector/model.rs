//! The snapshot's wire shape. The Vercel connector reads exactly these field
//! names, so a breaking change bumps `SCHEMA_VERSION` instead of editing a
//! field in place.

use serde::Serialize;

pub const SCHEMA_VERSION: u32 = 1;

/// The envelope POSTed to `<endpoint>/api/ingest`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub schema: u32,
    /// RFC 3339 UTC instant the snapshot was built.
    pub generated_at: String,
    /// The owner's IANA timezone (e.g. "Asia/Jakarta"); every local date and time below is in it.
    pub tz: String,
    pub sections: Sections,
}

/// Only study and calendar data. Adding a section here is a scope change.
#[derive(Debug, Clone, Serialize)]
pub struct Sections {
    pub study_today: StudyDay,
    pub study_courses: StudyCourses,
    pub study_assignments: StudyAssignments,
    pub study_schedule: StudySchedule,
    pub study_stats: StudyStats,
    pub calendar_list: CalendarList,
    pub calendar_events: CalendarEvents,
}

// ------------------------------------------------------------------ study

/// One planned study block for a day.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Block {
    pub key: String,
    pub label: String,
    pub detail: String,
    pub done: bool,
}

/// One merged calendar item on a study day.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DayItem {
    /// "school" (school calendar), "mine" (added in Dossier) or "assessment" (a tracked test).
    pub source: String,
    pub title: String,
    pub detail: String,
    /// "HH:MM" 24-hour local, or "" for all-day.
    pub start: String,
    pub end: String,
    /// US 12-hour text: "7:45 AM – 8:30 AM", "7:45 AM" or "All day".
    pub time_label: String,
    pub test: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NextTest {
    pub title: String,
    pub course: String,
    pub date: String,
    pub in_days: i64,
    pub practiced: bool,
}

/// A day of the study plan. `study_today` is one of these; `study_schedule` is a list.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyDay {
    /// "YYYY-MM-DD".
    pub date: String,
    /// "Monday" … "Sunday".
    pub weekday: String,
    /// The plan's name for the day, e.g. "Weekday · tutorial".
    pub label: String,
    pub school_day: bool,
    pub no_school: bool,
    pub absent: bool,
    /// The owner's note on what broke that day ("" when none).
    pub broke: String,
    pub blocks: Vec<Block>,
    pub items: Vec<DayItem>,
    /// Only on `study_today`: the nearest tracked test within 7 days.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_test: Option<NextTest>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssessmentRow {
    pub date: String,
    pub standard: String,
    /// The score as typed ("3", "88%", "" when not scored yet).
    pub score: String,
    pub score_num: Option<f64>,
    pub reassessed: bool,
    pub practiced: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Course {
    pub name: String,
    /// A course kind from the personal config, or null.
    pub kind: Option<String>,
    pub archived: bool,
    /// "YYYY-MM-DD" or "".
    pub reassess_deadline: String,
    pub deadline_in_days: Option<i64>,
    /// "improving" | "flat" | "declining" | null (fewer than three scores).
    pub trajectory: Option<String>,
    pub assessment_count: usize,
    /// Newest first, at most `MAX_ASSESSMENTS_PER_COURSE`.
    pub recent_assessments: Vec<AssessmentRow>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyCourses {
    pub courses: Vec<Course>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Assignment {
    pub date: String,
    /// Negative for past items.
    pub in_days: i64,
    /// "assessment" (tracked test), "schoolSummative" (from the school calendar,
    /// not tracked yet), "calendarTest" (a test added in Dossier's calendar) or
    /// "reassessDeadline" (a course's reassessment deadline).
    pub kind: String,
    pub title: String,
    pub course: Option<String>,
    /// Tracked assessments only.
    pub practiced: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyAssignments {
    pub from: String,
    pub to: String,
    /// Tracked assessments in the last `OVERDUE_LOOKBACK_DAYS` days with no score recorded yet.
    pub overdue: Vec<Assignment>,
    /// Everything due from today through `to`, soonest first.
    pub upcoming: Vec<Assignment>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudySchedule {
    pub from: String,
    pub to: String,
    pub days: Vec<StudyDay>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SatWeek {
    /// ISO week key, e.g. "2026-W43".
    pub week: String,
    pub monday: String,
    pub math: i64,
    pub rw: i64,
    pub total: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorPattern {
    pub domain: String,
    pub total: i64,
    /// The most common cause: "misread" | "concept gap" | "timing" | "careless".
    pub dominant: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PracticeTest {
    pub date: String,
    pub rw: Option<i64>,
    pub math: Option<i64>,
    pub total: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sat {
    pub math: i64,
    pub rw: i64,
    pub total: i64,
    pub target: i64,
    /// 0–1.
    pub progress: f64,
    pub math_share_pct: Option<i64>,
    pub pace_per_week: i64,
    /// Oldest first, 12 weeks.
    pub weekly: Vec<SatWeek>,
    pub error_count: i64,
    /// Over the last 4 weeks, largest first.
    pub error_patterns: Vec<ErrorPattern>,
    /// Official practice tests, newest first.
    pub practice_tests: Vec<PracticeTest>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DayCompletion {
    pub date: String,
    /// Share of that day's recorded blocks that were ticked, 0–1.
    pub fraction: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyStats {
    pub sat: Sat,
    /// The last 7 days, oldest first.
    pub recent_completion: Vec<DayCompletion>,
}

// --------------------------------------------------------------- calendar

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarList {
    /// Names of the visible calendars only.
    pub calendars: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEvent {
    /// A name from `calendar_list`.
    pub calendar: String,
    pub title: String,
    pub all_day: bool,
    /// Local start day "YYYY-MM-DD".
    pub date: String,
    /// Local last day "YYYY-MM-DD" (inclusive; equals `date` for one-day events).
    pub end_date: String,
    /// RFC 3339 with the owner's offset; for all-day events, local midnight.
    pub start: String,
    pub end: String,
    /// US 12-hour text: "4:30 PM – 5:15 PM" or "All day".
    pub time_label: String,
    pub location: Option<String>,
    /// "confirmed" | "tentative".
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEvents {
    pub from: String,
    pub to: String,
    pub events: Vec<CalendarEvent>,
    /// True when events were dropped to respect the size cap.
    pub truncated: bool,
}
