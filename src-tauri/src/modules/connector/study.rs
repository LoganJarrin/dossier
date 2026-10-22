//! Study sections of the snapshot, mapped from `study::export::snapshot` so
//! no study SQL or view logic is duplicated here. Import status (which names the account a
//! school calendar came from) is deliberately left out.

use chrono::NaiveDate;
use rusqlite::Connection;

use super::format::{self, clip, MAX_TEXT_CHARS};
use super::model::*;
use crate::core::error::AppResult;
use crate::modules::study::export::{self, CalItem, CoursesView, DayItems, SatView, Summative, TodayView, Trajectory};
use crate::core::day;

/// `study_assignments` looks this far ahead.
pub const ASSIGNMENT_DAYS: i64 = 120;
/// Unscored tracked tests this recent count as overdue.
pub const OVERDUE_LOOKBACK_DAYS: i64 = 30;
/// `study_schedule` covers today and the next 59 days.
pub const SCHEDULE_DAYS: i64 = 60;
pub const MAX_ASSESSMENTS_PER_COURSE: usize = 12;
pub const MAX_COURSES: usize = 30;
pub const MAX_ASSIGNMENTS: usize = 300;
pub const MAX_ITEMS_PER_DAY: usize = 40;
pub const MAX_PRACTICE_TESTS: usize = 10;
/// SAT error patterns cover this many weeks.
const PATTERN_WEEKS: i64 = 4;

fn source_name(s: &str) -> &'static str {
    match s {
        "google" => "school",
        "mine" => "mine",
        _ => "assessment",
    }
}

pub fn day_item(it: &CalItem) -> DayItem {
    DayItem {
        source: source_name(it.source).to_string(),
        title: clip(&it.title, MAX_TEXT_CHARS),
        detail: clip(&it.detail, MAX_TEXT_CHARS),
        time_label: format::time_label(&it.start, &it.end),
        start: it.start.clone(),
        end: it.end.clone(),
        test: it.test,
    }
}

/// Map the study module's day view onto the wire shape.
pub fn study_day(v: &TodayView, date: NaiveDate, with_next_test: bool) -> StudyDay {
    StudyDay {
        date: v.day.clone(),
        weekday: format::weekday_name(date).to_string(),
        label: v.label.to_string(),
        school_day: v.school_day,
        no_school: v.no_school,
        absent: v.absent,
        broke: clip(&v.broke, MAX_TEXT_CHARS),
        blocks: v
            .blocks
            .iter()
            .map(|b| Block { key: b.key.to_string(), label: b.label.clone(), detail: b.detail.clone(), done: b.done })
            .collect(),
        items: v.items.iter().take(MAX_ITEMS_PER_DAY).map(day_item).collect(),
        next_test: if with_next_test {
            v.next_test.as_ref().map(|t| NextTest {
                title: t.title.clone(),
                course: t.course.clone(),
                date: t.day.clone(),
                in_days: t.in_days,
                practiced: t.practiced,
            })
        } else {
            None
        },
    }
}

pub fn schedule(views: &[(NaiveDate, TodayView)], today: NaiveDate) -> StudySchedule {
    StudySchedule {
        from: day::fmt(today),
        to: day::fmt(day::shift(today, SCHEDULE_DAYS - 1)),
        days: views.iter().map(|(d, v)| study_day(v, *d, false)).collect(),
    }
}

fn trajectory_name(t: Trajectory) -> &'static str {
    match t {
        Trajectory::Improving => "improving",
        Trajectory::Flat => "flat",
        Trajectory::Declining => "declining",
    }
}

pub fn courses(view: &CoursesView) -> StudyCourses {
    let courses = view
        .courses
        .iter()
        .take(MAX_COURSES)
        .map(|c| Course {
            name: c.name.clone(),
            kind: c.kind.clone(),
            archived: c.archived,
            reassess_deadline: c.reassess_deadline.clone(),
            deadline_in_days: c.deadline_in_days,
            trajectory: c.trajectory.map(|t| trajectory_name(t).to_string()),
            assessment_count: c.assessments.len(),
            recent_assessments: c
                .assessments
                .iter()
                .take(MAX_ASSESSMENTS_PER_COURSE)
                .map(|a| AssessmentRow {
                    date: a.day.clone(),
                    standard: clip(&a.standard, MAX_TEXT_CHARS),
                    score: a.score.clone(),
                    score_num: a.score_num,
                    reassessed: a.reassessed,
                    practiced: a.practiced,
                })
                .collect(),
        })
        .collect();
    StudyCourses { courses }
}

fn assignment(date: &str, in_days: i64, kind: &str, title: &str, course: Option<&str>, practiced: Option<bool>) -> Assignment {
    Assignment {
        date: date.to_string(),
        in_days,
        kind: kind.to_string(),
        title: clip(title, MAX_TEXT_CHARS),
        course: course.map(str::to_string),
        practiced,
    }
}

/// Tracked tests, reassessment deadlines, untracked school summatives and
/// tests added in Dossier's calendar, today through `ASSIGNMENT_DAYS` ahead.
pub fn assignments(view: &CoursesView, summatives: &[Summative], days: &[DayItems], today: NaiveDate) -> StudyAssignments {
    let to = day::shift(today, ASSIGNMENT_DAYS);
    let mut upcoming = Vec::new();
    let mut overdue = Vec::new();
    for course in view.courses.iter().filter(|c| !c.archived) {
        for a in &course.assessments {
            if (0..=ASSIGNMENT_DAYS).contains(&a.in_days) {
                upcoming.push(assignment(&a.day, a.in_days, "assessment", &a.standard, Some(course.name.as_str()), Some(a.practiced)));
            } else if (-OVERDUE_LOOKBACK_DAYS..0).contains(&a.in_days) && a.score.trim().is_empty() && a.score_num.is_none() {
                overdue.push(assignment(&a.day, a.in_days, "assessment", &a.standard, Some(course.name.as_str()), Some(a.practiced)));
            }
        }
        if let Some(n) = course.deadline_in_days.filter(|n| (0..=ASSIGNMENT_DAYS).contains(n)) {
            upcoming.push(assignment(&course.reassess_deadline, n, "reassessDeadline", "Reassessment deadline", Some(course.name.as_str()), None));
        }
    }

    for s in summatives {
        let target = view.courses.iter().find(|c| !c.archived && s.kind.is_some() && c.kind.as_deref() == s.kind);
        let tracked = target.is_some_and(|c| c.assessments.iter().any(|a| a.day == s.day));
        if !tracked {
            upcoming.push(assignment(&s.day, s.in_days, "schoolSummative", &s.title, target.map(|c| c.name.as_str()), None));
        }
    }

    for day in days {
        let in_days = day::days_between_str(&day::fmt(today), &day.day);
        for it in day.items.iter().filter(|i| i.source == "mine" && i.test) {
            let course = (!it.detail.is_empty()).then_some(it.detail.as_str());
            upcoming.push(assignment(&day.day, in_days, "calendarTest", &it.title, course, None));
        }
    }

    upcoming.sort_by(|a, b| a.date.cmp(&b.date).then(a.title.cmp(&b.title)));
    upcoming.truncate(MAX_ASSIGNMENTS);
    overdue.sort_by(|a, b| a.date.cmp(&b.date));
    overdue.truncate(MAX_ASSIGNMENTS);
    StudyAssignments { from: day::fmt(today), to: day::fmt(to), overdue, upcoming }
}

pub fn stats(v: &SatView, today_v: &TodayView) -> StudyStats {
    let sat = Sat {
        math: v.counts.math,
        rw: v.counts.rw,
        total: v.counts.total,
        target: v.target,
        progress: v.progress,
        math_share_pct: v.math_share,
        pace_per_week: v.pace_per_week,
        weekly: v
            .weekly
            .iter()
            .map(|w| SatWeek { week: w.week.clone(), monday: w.monday.clone(), math: w.math, rw: w.rw, total: w.total })
            .collect(),
        error_count: v.error_count,
        error_patterns: v
            .patterns
            .iter()
            .map(|p| ErrorPattern { domain: p.domain.clone(), total: p.total, dominant: p.dominant.to_string() })
            .collect(),
        practice_tests: v
            .bluebook
            .iter()
            .take(MAX_PRACTICE_TESTS)
            .map(|b| PracticeTest { date: b.day.clone(), rw: b.rw, math: b.math, total: b.total })
            .collect(),
    };
    let recent_completion =
        today_v.strip.iter().map(|s| DayCompletion { date: s.day.clone(), fraction: s.fraction }).collect();
    StudyStats { sat, recent_completion }
}

/// Every study section for `today`.
pub struct StudySections {
    pub today: StudyDay,
    pub courses: StudyCourses,
    pub assignments: StudyAssignments,
    pub schedule: StudySchedule,
    pub stats: StudyStats,
}

pub fn build(c: &Connection, today: NaiveDate) -> AppResult<StudySections> {
    let reach = export::Reach { schedule_days: SCHEDULE_DAYS, ahead_days: ASSIGNMENT_DAYS, pattern_weeks: PATTERN_WEEKS };
    let s = export::snapshot(c, today, &reach)?;
    Ok(StudySections {
        today: study_day(&s.today, today, true),
        courses: courses(&s.courses),
        assignments: assignments(&s.courses, &s.summatives, &s.days, today),
        schedule: schedule(&s.schedule, today),
        stats: stats(&s.sat, &s.today),
    })
}
