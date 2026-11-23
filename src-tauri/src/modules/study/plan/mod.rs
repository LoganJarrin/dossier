//! The study plan as data: which blocks each day holds (the fixed weekly
//! schedule, narrowed by the school calendar), which of them are ticked, the
//! tracked assessments in a window, and the SAT question ledger. Views,
//! reminders, the Google Calendar sync and other modules read the plan here
//! instead of querying study tables themselves.

pub mod assessments;
pub mod sat;

use chrono::NaiveDate;
use rusqlite::{params, Connection};

use super::schedule::{schedule_for, Block};
use super::{calendar, school_source, store};
use crate::core::day;
use crate::core::error::{AppError, AppResult};

/// One planned block and whether it was ticked off.
#[derive(Debug, Clone, PartialEq)]
pub struct DayBlock {
    pub block: Block,
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlannedDay {
    pub date: NaiveDate,
    /// `YYYY-MM-DD`.
    pub day: String,
    pub label: &'static str,
    pub blocks: Vec<DayBlock>,
    /// The school calendar has classes on this day.
    pub school_day: bool,
    /// A weekday without classes that the school calendar still covers.
    pub no_school: bool,
}

impl PlannedDay {
    pub fn done_count(&self) -> usize {
        self.blocks.iter().filter(|b| b.done).count()
    }

    pub fn has_block(&self, key: &str) -> bool {
        self.blocks.iter().any(|b| b.block.key == key)
    }
}

fn ticked(c: &Connection, from: &str, to: &str) -> AppResult<Vec<(String, String)>> {
    store::rows(
        c,
        "SELECT day, block_key FROM study_day_blocks WHERE done = 1 AND day BETWEEN ?1 AND ?2",
        params![from, to],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
}

/// Every day in `[from, to]` with its blocks and done flags: one school
/// calendar read and one read of ticked blocks for the whole range.
pub fn days(c: &Connection, from: NaiveDate, to: NaiveDate) -> AppResult<Vec<PlannedDay>> {
    let (f, t) = (day::fmt(from), day::fmt(to));
    let events = school_source::events(c, &f, &t)?;
    let last_school_day = school_source::last_day(c)?;
    let ticked = ticked(c, &f, &t)?;
    Ok((0..=day::days_between(from, to))
        .map(|i| {
            let date = day::shift(from, i);
            let key = day::fmt(date);
            let school_day = calendar::is_school_day(&store::events_on(&events, &key));
            let no_school = calendar::is_no_school_weekday(date, school_day, &last_school_day);
            let schedule = schedule_for(day::dow_sun0(date), !no_school);
            let blocks = schedule
                .blocks
                .into_iter()
                .map(|block| {
                    let done = ticked.iter().any(|(d, k)| *d == key && k == block.key);
                    DayBlock { block, done }
                })
                .collect();
            PlannedDay { date, day: key, label: schedule.label, blocks, school_day, no_school }
        })
        .collect())
}

pub fn day(c: &Connection, date: NaiveDate) -> AppResult<PlannedDay> {
    days(c, date, date)?.pop().ok_or_else(|| AppError::Internal("an empty plan for one day".into()))
}

/// Tick or untick one of the day's blocks. Only ticked blocks are stored, so
/// a block is either done (a row) or not (no row).
pub fn tick(c: &Connection, date: NaiveDate, key: &str, done: bool) -> AppResult<()> {
    if !day(c, date)?.has_block(key) {
        return Err(AppError::invalid("That block isn't on this day's schedule."));
    }
    let day = day::fmt(date);
    if done {
        store::ensure_day(c, &day)?;
        c.execute(
            "INSERT INTO study_day_blocks(day, block_key, done) VALUES (?1, ?2, 1)
             ON CONFLICT(day, block_key) DO UPDATE SET done = 1",
            params![day, key],
        )?;
        c.execute("UPDATE study_days SET updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE day = ?1", [&day])?;
    } else {
        c.execute("DELETE FROM study_day_blocks WHERE day = ?1 AND block_key = ?2", params![day, key])?;
        store::prune_day(c, &day)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::test_conn;
    use super::*;

    fn d(s: &str) -> NaiveDate {
        day::parse(s).unwrap()
    }

    fn keys(p: &PlannedDay) -> Vec<&str> {
        p.blocks.iter().map(|b| b.block.key).collect()
    }

    #[test]
    fn a_range_follows_the_schedule_and_done_flags() {
        let c = test_conn();
        store::ensure_day(&c, "2026-10-13").unwrap();
        c.execute("INSERT INTO study_day_blocks VALUES ('2026-10-13', 'e', 1), ('2026-10-13', 's', 0)", []).unwrap();
        let week = days(&c, d("2026-10-12"), d("2026-10-18")).unwrap();
        assert_eq!(week.len(), 7);
        assert!(!week[0].has_block("m"), "Mon/Wed/Fri have no morning block");
        assert_eq!(keys(&week[1])[0], "m");
        assert_eq!(week[1].done_count(), 1, "a stored row with done = 0 is not done");
        assert_eq!(keys(&week[5]), ["build", "gym", "flex"]);
        assert!(days(&c, d("2026-10-12"), d("2026-10-11")).unwrap().is_empty());
    }

    #[test]
    fn blocks_tick_untick_and_must_be_scheduled() {
        let c = test_conn();
        let date = d("2026-10-06");
        tick(&c, date, "e", true).unwrap();
        assert!(day(&c, date).unwrap().blocks.iter().any(|b| b.block.key == "e" && b.done));
        tick(&c, date, "e", false).unwrap();
        let rows: i64 = c.query_row("SELECT COUNT(*) FROM study_day_blocks", [], |r| r.get(0)).unwrap();
        assert_eq!(rows, 0, "unticking removes the row");
        assert!(tick(&c, date, "build", true).is_err(), "a Saturday block on a Tuesday");
    }
}
