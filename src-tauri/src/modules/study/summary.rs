//! Read-only day and week views of the study plan: the Today page, the week
//! grid, and the summaries other modules (Home's brief and weekly review)
//! show. Built on `plan`, so every caller sees the same blocks.

use chrono::{NaiveDate, NaiveTime};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;

use super::agenda;
use super::calendar::{self, CalItem, GridDay};
use super::domain::DIRECTION_STRIP_DAYS;
use super::plan::{self, assessments, sat, PlannedDay};
use super::schedule;
use super::stats::{self, DomainPattern};
use super::store::{self, ImportStatus};
use super::vocab::{self, CAUSES};
use super::school_source;
use crate::core::day::{self, WeekRange};
use crate::core::error::AppResult;

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BlockView {
    pub key: &'static str,
    pub label: String,
    pub detail: String,
    pub done: bool,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StripDay {
    pub day: String,
    pub fraction: f64,
}

#[derive(Serialize, Clone, Debug, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct NextTest {
    pub title: String,
    pub course: String,
    pub day: String,
    pub in_days: i64,
    pub practiced: bool,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TodayView {
    pub day: String,
    pub label: &'static str,
    pub blocks: Vec<BlockView>,
    pub broke: String,
    pub absent: bool,
    pub school_day: bool,
    pub no_school: bool,
    pub strip: Vec<StripDay>,
    pub items: Vec<CalItem>,
    pub import: Option<ImportStatus>,
    pub next_test: Option<NextTest>,
}

fn block_views(p: &PlannedDay) -> Vec<BlockView> {
    p.blocks
        .iter()
        .map(|b| BlockView { key: b.block.key, label: b.block.label.clone(), detail: b.block.detail.clone(), done: b.done })
        .collect()
}

/// The day's free-text note and whether school was missed.
fn day_record(c: &Connection, day: &str) -> AppResult<(String, bool)> {
    Ok(c
        .query_row("SELECT broke, absent FROM study_days WHERE day = ?1", [day], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
        .unwrap_or_default())
}

pub fn today_view(c: &Connection, today: NaiveDate) -> AppResult<TodayView> {
    let p = plan::day(c, today)?;
    let (broke, absent) = day_record(c, &p.day)?;
    let items = agenda::day_items(c, today, today)?.into_iter().next().map(|d| d.items).unwrap_or_default();
    Ok(TodayView {
        blocks: block_views(&p),
        label: p.label,
        broke,
        absent,
        school_day: p.school_day,
        no_school: p.no_school,
        strip: strip(c, today)?,
        items,
        import: school_source::status(c, today)?,
        next_test: next_test(c, today, 7)?,
        day: p.day,
    })
}

/// Completion of the last week's days, out of the blocks each day had.
fn strip(c: &Connection, today: NaiveDate) -> AppResult<Vec<StripDay>> {
    let from = day::shift(today, -(DIRECTION_STRIP_DAYS - 1));
    Ok(plan::days(c, from, today)?
        .into_iter()
        .map(|p| {
            let flags: Vec<bool> = p.blocks.iter().map(|b| b.done).collect();
            StripDay { fraction: stats::day_completion(&flags), day: p.day }
        })
        .collect())
}

/// The nearest tracked assessment within `window` days, for Today and the widget.
pub fn next_test(c: &Connection, today: NaiveDate, window: i64) -> AppResult<Option<NextTest>> {
    let from = day::fmt(today);
    let to = day::fmt(day::shift(today, window));
    Ok(assessments::between(c, &from, &to)?.into_iter().next().map(|a| NextTest {
        in_days: day::days_between_str(&from, &a.day),
        title: a.standard,
        course: a.course,
        day: a.day,
        practiced: a.practiced,
    }))
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WeekDay {
    #[serde(flatten)]
    pub grid: GridDay,
    /// The before-school block on a school day.
    pub morning: Option<String>,
}

/// One row of the week's plan around school: a time and each day's block.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WeekRow {
    /// "5:00–6:30", or the day ("Sat") for a weekend row.
    pub time: String,
    /// A label per weekday, Monday first ("" where the day has no such block);
    /// a weekend row has one cell, the day's blocks in order.
    pub cells: Vec<String>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WeekView {
    pub monday: String,
    pub slots: Vec<(String, String)>,
    pub days: Vec<WeekDay>,
    pub has_other: bool,
    /// When the earliest weekday morning block starts ("7:00"); None when no weekday has one.
    pub morning_time: Option<String>,
    /// `[study.week].rows`, or else the timed blocks a weekday keeps without
    /// school, by time, minus the morning block. One cell spans the week.
    pub evening: Vec<WeekRow>,
    /// `[study.week].weekend`, or else Saturday's and Sunday's blocks.
    pub weekend: Vec<WeekRow>,
}

fn clock(t: NaiveTime) -> String {
    t.format("%-I:%M").to_string()
}

fn span((start, end): (NaiveTime, NaiveTime)) -> String {
    format!("{}–{}", clock(start), clock(end))
}

fn morning_time() -> Option<String> {
    (1..=5).filter_map(|dow| schedule::morning_block(dow).and_then(|b| b.times)).map(|(start, _)| start).min().map(clock)
}

fn evening_rows() -> Vec<WeekRow> {
    let configured = &crate::core::personal::get().study.week.rows;
    if !configured.is_empty() {
        return configured
            .iter()
            .map(|r| WeekRow { time: r.time.clone(), cells: r.text.clone().map_or_else(|| r.cells.clone(), |t| vec![t]) })
            .collect();
    }
    let days: Vec<Vec<schedule::Block>> = (1..=5)
        .map(|dow| {
            let morning = schedule::morning_block(dow).map(|b| b.key);
            schedule::schedule_for(dow, false).blocks.into_iter().filter(|b| b.times.is_some() && Some(b.key) != morning).collect()
        })
        .collect();
    let mut slots: Vec<(NaiveTime, NaiveTime)> = days.iter().flatten().filter_map(|b| b.times).collect();
    slots.sort();
    slots.dedup();
    slots
        .into_iter()
        .map(|slot| WeekRow {
            time: span(slot),
            cells: days.iter().map(|d| d.iter().find(|b| b.times == Some(slot)).map(|b| b.label.clone()).unwrap_or_default()).collect(),
        })
        .collect()
}

fn weekend_rows() -> Vec<WeekRow> {
    let configured = &crate::core::personal::get().study.week.weekend;
    if !configured.is_empty() {
        return configured.iter().map(|l| WeekRow { time: l.day.clone(), cells: vec![l.text.clone()] }).collect();
    }
    [(6, "Sat"), (0, "Sun")]
        .into_iter()
        .map(|(dow, name)| {
            let blocks: Vec<String> = schedule::schedule_for(dow, true)
                .blocks
                .iter()
                .map(|b| match b.times {
                    Some(t) => format!("{} {}", span(t), b.label),
                    None => b.label.clone(),
                })
                .collect();
            WeekRow { time: name.to_string(), cells: vec![blocks.join(" · ")] }
        })
        .collect()
}

pub fn week_view(c: &Connection, monday: NaiveDate) -> AppResult<WeekView> {
    let monday = day::monday_of(monday);
    let friday = day::shift(monday, 4);
    let events = school_source::events(c, &day::fmt(monday), &day::fmt(friday))?;
    let days: Vec<WeekDay> = (0..5)
        .map(|i| {
            let d = day::shift(monday, i);
            let key = day::fmt(d);
            let grid = calendar::grid_day(&key, &store::events_on(&events, &key));
            let morning = if grid.school { schedule::morning_block(day::dow_sun0(d)).map(|b| b.label) } else { None };
            WeekDay { grid, morning }
        })
        .collect();
    Ok(WeekView {
        monday: day::fmt(monday),
        slots: calendar::slots(),
        has_other: days.iter().any(|d| !d.grid.other.is_empty()),
        days,
        morning_time: morning_time(),
        evening: evening_rows(),
        weekend: weekend_rows(),
    })
}

// ---------------------------------------------------------------- for other modules

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DaySummary {
    pub day: String,
    pub label: &'static str,
    /// `(key, label, done)` in schedule order.
    pub blocks: Vec<(String, String, bool)>,
    pub done: usize,
    pub total: usize,
    pub absent: bool,
    pub school_day: bool,
    pub no_school: bool,
    pub next_test: Option<NextTest>,
    /// A school calendar is chosen or imported, so school days are known.
    pub calendar_known: bool,
}

/// Today's blocks and next test, without the Today page's strip and items.
pub fn day(c: &Connection, today: NaiveDate) -> AppResult<DaySummary> {
    let p = plan::day(c, today)?;
    let (_, absent) = day_record(c, &p.day)?;
    Ok(DaySummary {
        blocks: p.blocks.iter().map(|b| (b.block.key.to_string(), b.block.label.clone(), b.done)).collect(),
        done: p.done_count(),
        total: p.blocks.len(),
        label: p.label,
        absent,
        school_day: p.school_day,
        no_school: p.no_school,
        next_test: next_test(c, today, 7)?,
        calendar_known: school_source::status(c, today)?.is_some(),
        day: p.day,
    })
}

/// Done and planned blocks for one group of work (a course, the deep block, SAT, build).
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GroupTally {
    pub group: &'static str,
    pub name: String,
    /// The chart label: a course's `short_label`, or a short fixed name.
    pub short: String,
    pub done: i64,
    pub planned: i64,
}

/// Block groups besides the course kinds, in display order.
pub const FIXED_GROUPS: [&str; 4] = ["deep", "sat", "build", "other"];

/// Display order of block groups: the course kinds, then [`FIXED_GROUPS`].
pub fn groups() -> Vec<&'static str> {
    vocab::course_kinds().into_iter().chain(FIXED_GROUPS).collect()
}

/// A test coming up: a tracked assessment or one written into the calendar.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpcomingTest {
    pub day: String,
    pub title: String,
    pub course: String,
    pub practiced: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BluebookScore {
    pub day: String,
    pub rw: Option<i64>,
    pub math: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ReviewNote {
    pub worked: String,
    pub didnt: String,
    pub number_moved: String,
    pub priority: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WeekSummary {
    pub groups: Vec<GroupTally>,
    pub done: i64,
    pub planned: i64,
    pub sat: sat::Counts,
    /// Misses by domain; `counts` follow `causes`.
    pub misses: Vec<DomainPattern>,
    pub miss_count: i64,
    pub causes: Vec<&'static str>,
    pub bluebook: Vec<BluebookScore>,
    pub next_tests: Vec<UpcomingTest>,
    /// The ISO week key (`2026-W41`) and Study's own review for it, if written.
    pub iso_week: String,
    pub review: Option<ReviewNote>,
    pub calendar_known: bool,
}

fn group_short(group: &str, name: &str) -> String {
    match group {
        "deep" => "Deep".to_string(),
        "sat" => "SAT".to_string(),
        "build" => "Build".to_string(),
        "other" => "Other".to_string(),
        kind => vocab::course_kind(kind).and_then(|c| c.short_label.clone()).unwrap_or_else(|| name.to_string()),
    }
}

fn group_name(group: &str, courses: &[(String, String)]) -> String {
    if let Some((_, name)) = courses.iter().find(|(k, _)| k == group) {
        return name.clone();
    }
    if let Some(course) = vocab::course_kind(group) {
        return course.name.clone();
    }
    match group {
        "deep" => "Deep block",
        "sat" => "SAT",
        "build" => "Build",
        _ => "Other",
    }
    .to_string()
}

/// Done and planned per group over `days`, in [`groups`] order; a group with
/// nothing planned is left out.
pub fn tally_groups(c: &Connection, days: &[PlannedDay]) -> AppResult<Vec<GroupTally>> {
    let courses: Vec<(String, String)> = store::rows(
        c,
        "SELECT kind, name FROM study_courses WHERE archived = 0 AND kind IS NOT NULL ORDER BY ord, id",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(groups()
        .into_iter()
        .map(|g| {
            let mine: Vec<bool> = days.iter().flat_map(|p| p.blocks.iter()).filter(|b| b.block.group == g).map(|b| b.done).collect();
            let name = group_name(g, &courses);
            GroupTally { group: g, short: group_short(g, &name), name, done: mine.iter().filter(|d| **d).count() as i64, planned: mine.len() as i64 }
        })
        .filter(|t| t.planned > 0)
        .collect())
}

/// At most this many upcoming tests are listed.
const MAX_TESTS: usize = 20;

/// Tracked assessments and hand-written tests between two days, inclusive.
pub fn tests_between(c: &Connection, from: NaiveDate, to: NaiveDate) -> AppResult<Vec<UpcomingTest>> {
    let (f, t) = (day::fmt(from), day::fmt(to));
    let mut out: Vec<UpcomingTest> = assessments::between(c, &f, &t)?
        .into_iter()
        .map(|a| UpcomingTest { day: a.day, title: a.standard, course: a.course, practiced: a.practiced })
        .chain(
            assessments::calendar_tests_between(c, &f, &t)?
                .into_iter()
                .map(|e| UpcomingTest { day: e.day, title: e.title, course: e.class_name, practiced: false }),
        )
        .collect();
    out.sort_by(|a, b| (&a.day, &a.title).cmp(&(&b.day, &b.title)));
    out.truncate(MAX_TESTS);
    Ok(out)
}

/// The week in `range`: blocks against the plan, SAT volume and misses,
/// Bluebook scores, next week's tests and the week's review.
pub fn week(c: &Connection, range: &WeekRange) -> AppResult<WeekSummary> {
    let (from, to) = (day::fmt(range.monday), day::fmt(range.sunday));
    let groups = tally_groups(c, &plan::days(c, range.monday, range.sunday)?)?;
    let pairs: Vec<(String, String)> = store::rows(
        c,
        "SELECT domain, cause FROM study_sat_errors WHERE day BETWEEN ?1 AND ?2 ORDER BY id",
        [&from, &to],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let misses = stats::aggregate_errors(pairs.iter().map(|(d, c)| (d.as_str(), c.as_str())));
    let bluebook = store::rows(
        c,
        "SELECT day, rw, math FROM study_bluebook_tests WHERE day BETWEEN ?1 AND ?2 ORDER BY day, id",
        [&from, &to],
        |r| Ok(BluebookScore { day: r.get(0)?, rw: r.get(1)?, math: r.get(2)? }),
    )?;
    let iso_week = range.iso_week();
    let review = c
        .query_row(
            "SELECT worked, didnt, number_moved, priority FROM study_reviews WHERE week = ?1",
            [&iso_week],
            |r| Ok(ReviewNote { worked: r.get(0)?, didnt: r.get(1)?, number_moved: r.get(2)?, priority: r.get(3)? }),
        )
        .optional()?;
    let next = range.next();
    Ok(WeekSummary {
        done: groups.iter().map(|g| g.done).sum(),
        planned: groups.iter().map(|g| g.planned).sum(),
        groups,
        sat: sat::volume_between(c, &from, &to)?,
        miss_count: misses.iter().map(|m| m.total).sum(),
        misses,
        causes: CAUSES.to_vec(),
        bluebook,
        next_tests: tests_between(c, next.monday, next.sunday)?,
        iso_week,
        review,
        calendar_known: school_source::status(c, range.monday)?.is_some(),
    })
}

#[cfg(test)]
mod tests {
    use super::super::test_conn;
    use super::*;

    fn d(s: &str) -> NaiveDate {
        day::parse(s).unwrap()
    }

    #[test]
    fn today_reflects_blocks_and_strip() {
        let c = test_conn();
        store::ensure_day(&c, "2026-10-06").unwrap();
        c.execute("INSERT INTO study_day_blocks VALUES ('2026-10-06', 'm', 1), ('2026-10-06', 'e', 0)", []).unwrap();
        let v = today_view(&c, d("2026-10-06")).unwrap();
        assert_eq!(v.blocks[0].label, "Calculus morning");
        assert!(v.blocks[0].done);
        assert_eq!(v.strip.len(), 7);
        let scheduled = v.blocks.len() as f64;
        assert_eq!(v.strip[6].fraction, 1.0 / scheduled, "one of the day's blocks, not one of the two clicked");
        assert_eq!(v.strip[0].fraction, 0.0);
        assert!(!v.no_school, "no import means no 'no school' claim");
    }

    #[test]
    fn next_test_within_window() {
        let c = test_conn();
        c.execute(
            "INSERT INTO study_assessments(course_id, day, standard) SELECT id, '2026-10-09', 'Unit 2' FROM study_courses WHERE kind = 'precalc'",
            [],
        )
        .unwrap();
        let t = next_test(&c, d("2026-10-06"), 7).unwrap().unwrap();
        assert_eq!((t.title.as_str(), t.in_days), ("Unit 2", 3));
        assert!(next_test(&c, d("2026-09-01"), 7).unwrap().is_none());
        assert_eq!(day(&c, d("2026-10-06")).unwrap().next_test, Some(t));
    }

    #[test]
    fn blank_days_are_pruned() {
        let c = test_conn();
        store::ensure_day(&c, "2026-10-06").unwrap();
        store::prune_day(&c, "2026-10-06").unwrap();
        let n: i64 = c.query_row("SELECT COUNT(*) FROM study_days", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn week_tallies_blocks_by_group_and_lists_next_weeks_tests() {
        let c = test_conn();
        store::ensure_day(&c, "2026-10-06").unwrap();
        c.execute("INSERT INTO study_day_blocks VALUES ('2026-10-06', 'm', 1)", []).unwrap();
        c.execute(
            "INSERT INTO study_assessments(course_id, day, standard) SELECT id, '2026-10-14', 'Unit 3' FROM study_courses WHERE kind = 'precalc'",
            [],
        )
        .unwrap();
        let w = week(&c, &WeekRange::containing(d("2026-10-06"))).unwrap();
        let precalc = w.groups.iter().find(|g| g.group == "precalc").unwrap();
        assert_eq!((precalc.name.as_str(), precalc.done), ("Calculus", 1));
        assert_eq!(w.groups.first().map(|g| g.group), Some("precalc"));
        assert_eq!(w.next_tests.len(), 1);
        assert!(!w.calendar_known);
    }

    #[test]
    fn the_week_grid_rows_come_from_the_schedule() {
        let c = test_conn();
        let w = week_view(&c, d("2026-10-05")).unwrap();
        assert_eq!(w.morning_time.as_deref(), Some("7:00"));
        let rows: Vec<(&str, Vec<&str>)> = w.evening.iter().map(|r| (r.time.as_str(), r.cells.iter().map(String::as_str).collect())).collect();
        assert_eq!(
            rows,
            [
                ("5:00–6:30", vec!["Deep block"; 5]),
                ("7:00–8:00", vec!["SAT session", "History session", "SAT session", "History session", "SAT session"]),
            ]
        );
        assert_eq!(w.weekend[0].time, "Sat");
        assert_eq!(w.weekend[0].cells, ["9:00–1:00 Build · 2:00–3:30 Gym · Flex block"]);
        assert_eq!(w.weekend[1].cells, ["9:00–1:00 Build · SAT practice section · Weekly review"]);
    }
}
