//! Read-only snapshot of Study for other modules (the Claude connector). A
//! thin wrapper over the current view builders, so readers depend on this
//! one function instead of Study's commands; Study may restructure what is
//! behind it.

use chrono::NaiveDate;
use chrono_tz::Tz;
use rusqlite::Connection;

use crate::core::day;
use crate::core::error::AppResult;

pub use super::calendar::{CalItem, Summative};
pub use super::agenda::DayItems;
pub use super::cmd_courses::CoursesView;
pub use super::cmd_sat::SatView;
pub use super::summary::TodayView;
pub use super::stats::Trajectory;

/// How far the snapshot reaches.
pub struct Reach {
    /// Days in `schedule`, today first.
    pub schedule_days: i64,
    /// Days ahead `summatives` and `days` cover.
    pub ahead_days: i64,
    /// Weeks of SAT error patterns.
    pub pattern_weeks: i64,
}

pub struct Snapshot {
    pub today: TodayView,
    pub courses: CoursesView,
    pub sat: SatView,
    /// One day view per day, today first.
    pub schedule: Vec<(NaiveDate, TodayView)>,
    /// Upcoming school summatives from the school calendar.
    pub summatives: Vec<Summative>,
    /// Calendar items per day, today through `ahead_days`.
    pub days: Vec<DayItems>,
}

pub fn snapshot(c: &Connection, today: NaiveDate, reach: &Reach) -> AppResult<Snapshot> {
    let to = day::shift(today, reach.ahead_days);
    let mut schedule = Vec::with_capacity(reach.schedule_days.max(0) as usize);
    for i in 0..reach.schedule_days {
        let d = day::shift(today, i);
        schedule.push((d, super::summary::today_view(c, d)?));
    }
    let events = super::school_source::events(c, &day::fmt(today), &day::fmt(to))?;
    Ok(Snapshot {
        today: super::summary::today_view(c, today)?,
        courses: super::cmd_courses::courses_view(c, today)?,
        sat: super::cmd_sat::sat_view(c, today, Some(reach.pattern_weeks))?,
        schedule,
        summatives: super::calendar::upcoming_summatives(&events, today, reach.ahead_days),
        days: super::agenda::day_items(c, today, to)?,
    })
}

/// The timezone Study shows days in.
pub fn timezone(c: &Connection) -> Tz {
    super::settings::effective_timezone(c)
}
