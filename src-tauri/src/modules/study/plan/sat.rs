//! The SAT question ledger. `study_sat_count_log` is the only record: every
//! applied bump is a dated row, imported totals are 'baseline' rows, and the
//! counts are the log's sums, so they can never drift from it.

use chrono::NaiveDate;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use super::super::store;
use super::super::vocab::SatSection;
use crate::core::day;
use crate::core::error::AppResult;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub math: i64,
    pub rw: i64,
    pub total: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Bump {
    pub section: SatSection,
    pub delta: i64,
}

fn section_count(c: &Connection, section: SatSection) -> AppResult<i64> {
    Ok(c.query_row(
        "SELECT MAX(0, COALESCE(SUM(delta), 0)) FROM study_sat_count_log WHERE section = ?1",
        [section],
        |r| r.get(0),
    )?)
}

/// Questions done per section, from the whole log.
pub fn counts(c: &Connection) -> AppResult<Counts> {
    let (math, rw) = (section_count(c, SatSection::Math)?, section_count(c, SatSection::Rw)?);
    Ok(Counts { math, rw, total: math + rw })
}

pub fn last_bump(c: &Connection) -> AppResult<Option<Bump>> {
    Ok(c.query_row(
        "SELECT section, delta FROM study_sat_count_log WHERE kind = 'bump' ORDER BY id DESC LIMIT 1",
        [],
        |r| Ok(Bump { section: r.get(0)?, delta: r.get(1)? }),
    )
    .optional()?)
}

/// Bumps made on or after `from`, as `(day, section, delta)`, for the weekly chart.
pub fn bumps_since(c: &Connection, from: NaiveDate) -> AppResult<Vec<(NaiveDate, SatSection, i64)>> {
    Ok(store::rows(
        c,
        "SELECT day, section, delta FROM study_sat_count_log WHERE kind = 'bump' AND day >= ?1",
        [day::fmt(from)],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, SatSection>(1)?, r.get::<_, i64>(2)?)),
    )?
    .into_iter()
    .filter_map(|(d, s, n)| Some((day::parse(&d)?, s, n)))
    .collect())
}

/// Questions added by bumps in `[from, to]` (`YYYY-MM-DD`), per section, never below zero.
pub fn volume_between(c: &Connection, from: &str, to: &str) -> AppResult<Counts> {
    let rows: Vec<(SatSection, i64)> = store::rows(
        c,
        "SELECT section, COALESCE(SUM(delta), 0) FROM study_sat_count_log
         WHERE kind = 'bump' AND day BETWEEN ?1 AND ?2 GROUP BY section",
        params![from, to],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let of = |s: SatSection| rows.iter().filter(|(k, _)| *k == s).map(|(_, n)| *n).sum::<i64>().max(0);
    let (math, rw) = (of(SatSection::Math), of(SatSection::Rw));
    Ok(Counts { math, rw, total: math + rw })
}

/// Add `delta` questions to `section` on `day`, clamped so the count stays at
/// or above zero. Returns the delta actually applied (and logged).
pub fn bump(c: &mut Connection, day: &str, section: SatSection, delta: i64) -> AppResult<i64> {
    let tx = c.transaction()?;
    let applied = bump_on(&tx, day, section, delta)?;
    tx.commit()?;
    Ok(applied)
}

/// [`bump`] inside a transaction the caller already holds.
pub fn bump_on(c: &Connection, day: &str, section: SatSection, delta: i64) -> AppResult<i64> {
    let current = section_count(c, section)?;
    let applied = (current + delta).max(0) - current;
    if applied != 0 {
        c.execute(
            "INSERT INTO study_sat_count_log(day, section, delta) VALUES (?1, ?2, ?3)",
            params![day, section, applied],
        )?;
    }
    Ok(applied)
}

/// Record imported totals that no logged bump explains, so the counts match
/// the source while the weekly chart never shows its history as one week.
pub fn add_baseline(c: &Connection, day: &str, section: SatSection, delta: i64) -> AppResult<()> {
    if delta != 0 {
        c.execute(
            "INSERT INTO study_sat_count_log(day, section, delta, kind) VALUES (?1, ?2, ?3, 'baseline')",
            params![day, section, delta],
        )?;
    }
    Ok(())
}

/// Reverse the most recent bump made in the app. Repeatable back to the last
/// import (its baseline), never into imported history.
pub fn undo(c: &mut Connection) -> AppResult<Option<Bump>> {
    let last: Option<(i64, SatSection, i64)> = c
        .query_row(
            "SELECT id, section, delta FROM study_sat_count_log
             WHERE kind = 'bump' AND id > COALESCE((SELECT MAX(id) FROM study_sat_count_log WHERE kind = 'baseline'), 0)
             ORDER BY id DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((id, section, delta)) = last else { return Ok(None) };
    c.execute("DELETE FROM study_sat_count_log WHERE id = ?1", [id])?;
    Ok(Some(Bump { section, delta }))
}

#[cfg(test)]
mod tests {
    use super::super::super::test_conn;
    use super::*;

    #[test]
    fn bumps_clamp_and_undo_back_to_the_baseline() {
        let mut c = test_conn();
        add_baseline(&c, "2026-10-01", SatSection::Math, 100).unwrap();
        assert_eq!(bump(&mut c, "2026-10-05", SatSection::Math, 40).unwrap(), 40);
        assert_eq!(bump(&mut c, "2026-10-06", SatSection::Rw, -50).unwrap(), 0, "clamped at zero, nothing logged");
        assert_eq!(counts(&c).unwrap(), Counts { math: 140, rw: 0, total: 140 });
        assert_eq!(volume_between(&c, "2026-10-01", "2026-10-31").unwrap().math, 40, "baselines are not volume");
        assert_eq!(undo(&mut c).unwrap(), Some(Bump { section: SatSection::Math, delta: 40 }));
        assert_eq!(undo(&mut c).unwrap(), None, "never into imported history");
        assert_eq!(counts(&c).unwrap().math, 100);
    }
}
