//! The two ungraded practice loops: Albert.io sets per Precalc unit (before and
//! after the summative) and the weekly Physics sheet. Writes are in `write.rs`.

use chrono::NaiveDate;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use super::domain::SHEET_HISTORY_WEEKS;
use super::store;
use crate::core::day;
use crate::core::error::AppResult;

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AlbertSet {
    pub id: i64,
    pub unit: String,
    pub before: bool,
    pub after: bool,
}

#[derive(Serialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Sheet {
    pub week: String,
    pub done: bool,
    pub miss_topics: String,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PracticeView {
    pub albert: Vec<AlbertSet>,
    pub current: Sheet,
    pub past: Vec<Sheet>,
}

/// This ISO week's sheet, or a blank one.
pub fn sheet(c: &Connection, week: &str) -> AppResult<Sheet> {
    Ok(c
        .query_row("SELECT done, miss_topics FROM study_physics_sheets WHERE week = ?1", [week], |r| {
            Ok(Sheet { week: week.to_string(), done: r.get(0)?, miss_topics: r.get(1)? })
        })
        .optional()?
        .unwrap_or(Sheet { week: week.to_string(), done: false, miss_topics: String::new() }))
}

pub fn practice_view(c: &Connection, today: NaiveDate) -> AppResult<PracticeView> {
    let albert = store::rows(
        c,
        "SELECT id, unit, before_done, after_done FROM study_albert_sets ORDER BY ord, id",
        [],
        |r| Ok(AlbertSet { id: r.get(0)?, unit: r.get(1)?, before: r.get(2)?, after: r.get(3)? }),
    )?;
    let week = day::iso_week_key(today);
    let past = store::rows(
        c,
        "SELECT week, done, miss_topics FROM study_physics_sheets WHERE week <> ?1 ORDER BY week DESC LIMIT ?2",
        params![week, SHEET_HISTORY_WEEKS as i64],
        |r| Ok(Sheet { week: r.get(0)?, done: r.get(1)?, miss_topics: r.get(2)? }),
    )?;
    Ok(PracticeView { albert, current: sheet(c, &week)?, past })
}

#[cfg(test)]
mod tests {
    use super::super::{test_conn, write};
    use super::*;

    #[test]
    fn blank_sheets_are_deleted() {
        let c = test_conn();
        write::set_sheet(&c, "2026-W41", false, "inclines").unwrap();
        write::set_sheet(&c, "2026-W40", true, "").unwrap();
        let v = practice_view(&c, day::parse("2026-10-06").unwrap()).unwrap();
        assert_eq!(v.current.miss_topics, "inclines");
        assert_eq!(v.past.len(), 1);
        write::set_sheet(&c, "2026-W41", false, "").unwrap();
        let n: i64 = c.query_row("SELECT COUNT(*) FROM study_physics_sheets", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        assert_eq!(v.albert.len(), crate::core::personal::get().study.albert_units.len());
    }
}
