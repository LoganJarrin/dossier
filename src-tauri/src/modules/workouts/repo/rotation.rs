//! Rotation log ⇄ SQLite (`workouts_rotation`).

use rusqlite::{Connection, OptionalExtension};

use super::cache::write_guard;
use crate::core::error::AppResult;

#[derive(Clone, Debug, PartialEq)]
pub struct Rotation {
    pub id: i64,
    pub pattern_id: String,
    pub from_name: String,
    pub to_name: String,
    pub effective_from: String,
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Rotation> {
    Ok(Rotation {
        id: r.get(0)?,
        pattern_id: r.get(1)?,
        from_name: r.get(2)?,
        to_name: r.get(3)?,
        effective_from: r.get(4)?,
    })
}

const COLS: &str = "id, pattern_id, from_name, to_name, effective_from";

pub fn insert(c: &Connection, pattern_id: &str, from: &str, to: &str, effective_from: &str) -> AppResult<()> {
    let _g = write_guard();
    c.execute(
        "INSERT INTO workouts_rotation(pattern_id, from_name, to_name, effective_from) VALUES (?1,?2,?3,?4)",
        (pattern_id, from, to, effective_from),
    )?;
    Ok(())
}

/// Most recent rotation of one pattern.
pub fn latest(c: &Connection, pattern_id: &str) -> AppResult<Option<Rotation>> {
    Ok(c
        .query_row(
            &format!("SELECT {COLS} FROM workouts_rotation WHERE pattern_id = ?1 ORDER BY id DESC LIMIT 1"),
            [pattern_id],
            row,
        )
        .optional()?)
}

/// Most recent rotation of every pattern that has one.
pub fn latest_all(c: &Connection) -> AppResult<Vec<Rotation>> {
    let mut st = c.prepare(&format!(
        "SELECT {COLS} FROM workouts_rotation
         WHERE id IN (SELECT MAX(id) FROM workouts_rotation GROUP BY pattern_id)"
    ))?;
    let out = st.query_map([], row)?.collect::<Result<_, _>>()?;
    Ok(out)
}

pub fn delete(c: &Connection, id: i64) -> AppResult<()> {
    let _g = write_guard();
    c.execute("DELETE FROM workouts_rotation WHERE id = ?1", [id])?;
    Ok(())
}
