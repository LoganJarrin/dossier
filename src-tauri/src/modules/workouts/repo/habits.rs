//! Habit list writes (`workouts_habit`); the log of each day is in `logs`.

use rusqlite::Connection;

use super::cache::write_guard;
use crate::core::error::AppResult;

/// Returns whether a habit with `id` existed.
pub fn update_habit(c: &Connection, id: &str, name: &str, detail: &str, schedule: &str, archived: bool) -> AppResult<bool> {
    let _g = write_guard();
    let n = c.execute(
        "UPDATE workouts_habit SET name = ?2, detail = ?3, schedule = ?4, archived = ?5 WHERE id = ?1",
        (id, name, detail, schedule, archived),
    )?;
    Ok(n > 0)
}

/// Appends a habit at the end of the list.
pub fn insert_habit(c: &Connection, id: &str, name: &str, detail: &str, schedule: &str) -> AppResult<()> {
    let _g = write_guard();
    c.execute(
        "INSERT INTO workouts_habit(id, name, detail, schedule, position)
         VALUES (?1,?2,?3,?4,(SELECT COALESCE(MAX(position), -1) + 1 FROM workouts_habit))",
        (id, name, detail, schedule),
    )?;
    Ok(())
}
