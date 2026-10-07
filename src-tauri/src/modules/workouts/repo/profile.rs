//! The training profile ("training since" + weekly gain target), kept in the
//! legacy `workouts_block` table. Training is open-ended now: the `days` and
//! `closed_at` columns are unused, and saving collapses the table to one row.

use rusqlite::{params, Connection};

use super::cache::write_guard;
use crate::core::error::AppResult;
use crate::modules::workouts::model::{TrainingProfile, LEGACY_BLOCK_DAYS};

/// Earliest start date across all rows, and the gain target of the row that
/// used to be active (newest open, else newest). None when the table is empty.
pub fn load_profile(c: &Connection) -> AppResult<Option<TrainingProfile>> {
    let (since, target): (Option<String>, Option<f64>) = c.query_row(
        "SELECT (SELECT MIN(start_date) FROM workouts_block),
                (SELECT target_weekly_gain FROM workouts_block
                 ORDER BY (closed_at IS NULL) DESC, start_date DESC, id DESC LIMIT 1)",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(match (since, target) {
        (Some(since), Some(target_weekly_gain)) => Some(TrainingProfile { since, target_weekly_gain }),
        _ => None,
    })
}

/// Replace whatever rows exist with a single profile row. Run inside a
/// transaction when atomicity matters (the caller owns it).
pub fn save_profile(c: &Connection, p: &TrainingProfile) -> AppResult<()> {
    let _g = write_guard();
    c.execute("DELETE FROM workouts_block", [])?;
    c.execute(
        "INSERT INTO workouts_block(name, start_date, days, target_weekly_gain) VALUES ('Training', ?1, ?2, ?3)",
        params![p.since, LEGACY_BLOCK_DAYS, p.target_weekly_gain],
    )?;
    Ok(())
}
