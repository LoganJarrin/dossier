//! Per-day writes: sets, exercise state, meals, foods, habits, bodyweight.

use rusqlite::{params, Connection};

use super::cache::write_guard;
use crate::core::error::AppResult;
use crate::modules::workouts::model::{FoodEntry, HabitStatus, SetEntry};

pub fn touch_day(c: &Connection, date: &str) -> AppResult<()> {
    let _g = write_guard();
    c.execute(
        "INSERT INTO workouts_day_log(date) VALUES (?1)
         ON CONFLICT(date) DO UPDATE SET updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')",
        [date],
    )?;
    Ok(())
}

/// progress LOG_SET: write one set and trim the list to `set_count` entries.
pub fn put_set(
    c: &Connection,
    date: &str,
    key: &str,
    idx: i64,
    set_count: i64,
    e: &SetEntry,
) -> AppResult<()> {
    let _g = write_guard();
    touch_day(c, date)?;
    c.execute(
        "DELETE FROM workouts_set_entry WHERE date = ?1 AND exercise_key = ?2 AND idx >= ?3",
        params![date, key, set_count],
    )?;
    if e.weight.is_none() && e.reps.is_none() && !e.skipped {
        c.execute(
            "DELETE FROM workouts_set_entry WHERE date = ?1 AND exercise_key = ?2 AND idx = ?3",
            params![date, key, idx],
        )?;
        return Ok(());
    }
    c.execute(
        "INSERT INTO workouts_set_entry(date, exercise_key, idx, weight, reps, skipped)
         VALUES (?1,?2,?3,?4,?5,?6)
         ON CONFLICT(date, exercise_key, idx) DO UPDATE SET weight = excluded.weight,
           reps = excluded.reps, skipped = excluded.skipped,
           updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')",
        params![date, key, idx, e.weight, e.reps, e.skipped],
    )?;
    Ok(())
}

#[derive(Clone, Copy)]
pub enum ExField {
    Skipped,
    Note,
    Variant,
    Swap,
}

/// Upsert one column of `workouts_exercise_log`.
pub fn put_ex_field(c: &Connection, date: &str, key: &str, field: ExField, text: &str, flag: bool) -> AppResult<()> {
    let _g = write_guard();
    touch_day(c, date)?;
    c.execute(
        "INSERT INTO workouts_exercise_log(date, exercise_key) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
        params![date, key],
    )?;
    let sql = match field {
        ExField::Skipped => "UPDATE workouts_exercise_log SET skipped = ?3 WHERE date = ?1 AND exercise_key = ?2",
        ExField::Note => "UPDATE workouts_exercise_log SET note = ?3 WHERE date = ?1 AND exercise_key = ?2",
        ExField::Variant => "UPDATE workouts_exercise_log SET variant = ?3 WHERE date = ?1 AND exercise_key = ?2",
        ExField::Swap => "UPDATE workouts_exercise_log SET swap = ?3 WHERE date = ?1 AND exercise_key = ?2",
    };
    match field {
        ExField::Skipped => c.execute(sql, params![date, key, flag])?,
        _ => c.execute(sql, params![date, key, text])?,
    };
    Ok(())
}

/// One day's own fields, replacing what was there.
pub fn put_day(c: &Connection, date: &str, vacation: bool, notes: &str, sleep: &str) -> AppResult<()> {
    let _g = write_guard();
    touch_day(c, date)?;
    c.execute(
        "UPDATE workouts_day_log SET vacation = ?2, notes = ?3, sleep = ?4 WHERE date = ?1",
        params![date, vacation, notes, sleep],
    )?;
    Ok(())
}

/// An exercise's whole state on one day, replacing what was there.
pub fn put_exercise_log(c: &Connection, date: &str, key: &str, skipped: bool, note: &str, variant: &str, swap: &str) -> AppResult<()> {
    let _g = write_guard();
    touch_day(c, date)?;
    c.execute(
        "INSERT INTO workouts_exercise_log(date, exercise_key, skipped, note, variant, swap) VALUES (?1,?2,?3,?4,?5,?6)
         ON CONFLICT(date, exercise_key) DO UPDATE SET skipped = excluded.skipped, note = excluded.note,
           variant = excluded.variant, swap = excluded.swap",
        params![date, key, skipped, note, variant, swap],
    )?;
    Ok(())
}

pub fn set_vacation(c: &Connection, date: &str, value: bool) -> AppResult<()> {
    let _g = write_guard();
    touch_day(c, date)?;
    c.execute("UPDATE workouts_day_log SET vacation = ?2 WHERE date = ?1", params![date, value])?;
    Ok(())
}

pub fn set_notes(c: &Connection, date: &str, notes: &str) -> AppResult<()> {
    let _g = write_guard();
    touch_day(c, date)?;
    c.execute("UPDATE workouts_day_log SET notes = ?2 WHERE date = ?1", params![date, notes])?;
    Ok(())
}

/// status: Some("eaten" | "skipped") or None to clear (alts use `put_meal_alt`).
pub fn put_meal_status(c: &Connection, date: &str, meal: &str, status: Option<&str>) -> AppResult<()> {
    let _g = write_guard();
    touch_day(c, date)?;
    match status {
        None => {
            c.execute("DELETE FROM workouts_meal_log WHERE date = ?1 AND meal_key = ?2", params![date, meal])?;
        }
        Some(s) => {
            c.execute(
                "INSERT INTO workouts_meal_log(date, meal_key, status) VALUES (?1,?2,?3)
                 ON CONFLICT(date, meal_key) DO UPDATE SET status = excluded.status,
                   alt_name = NULL, alt_protein = NULL, alt_calories = NULL",
                params![date, meal, s],
            )?;
        }
    }
    Ok(())
}

pub fn put_meal_alt(c: &Connection, date: &str, meal: &str, alt: &FoodEntry) -> AppResult<()> {
    let _g = write_guard();
    touch_day(c, date)?;
    c.execute(
        "INSERT INTO workouts_meal_log(date, meal_key, status, alt_name, alt_protein, alt_calories)
         VALUES (?1,?2,'alt',?3,?4,?5)
         ON CONFLICT(date, meal_key) DO UPDATE SET status = 'alt', alt_name = excluded.alt_name,
           alt_protein = excluded.alt_protein, alt_calories = excluded.alt_calories",
        params![date, meal, alt.name, alt.protein, alt.calories],
    )?;
    Ok(())
}

pub fn add_food(c: &Connection, date: &str, f: &FoodEntry) -> AppResult<()> {
    let _g = write_guard();
    touch_day(c, date)?;
    let pos: i64 = c.query_row(
        "SELECT COALESCE(MAX(position), -1) + 1 FROM workouts_food_entry WHERE date = ?1",
        [date],
        |r| r.get(0),
    )?;
    c.execute(
        "INSERT OR REPLACE INTO workouts_food_entry(id, date, name, protein, calories, position)
         VALUES (?1,?2,?3,?4,?5,?6)",
        params![f.id, date, f.name, f.protein, f.calories, pos],
    )?;
    Ok(())
}

/// progress SAVE_FOOD: ignored when a food with the same name (any case) exists.
pub fn save_food(c: &Connection, f: &FoodEntry) -> AppResult<bool> {
    let _g = write_guard();
    let pos: i64 = c.query_row(
        "SELECT COALESCE(MAX(position), -1) + 1 FROM workouts_saved_food",
        [],
        |r| r.get(0),
    )?;
    let n = c.execute(
        "INSERT INTO workouts_saved_food(id, name, protein, calories, position) VALUES (?1,?2,?3,?4,?5)
         ON CONFLICT DO NOTHING",
        params![f.id, f.name, f.protein, f.calories, pos],
    )?;
    Ok(n > 0)
}

pub fn load_saved_foods(c: &Connection) -> AppResult<Vec<FoodEntry>> {
    let mut st = c.prepare(
        "SELECT id, name, protein, calories FROM workouts_saved_food ORDER BY position, rowid",
    )?;
    let out = st
        .query_map([], |r| {
            Ok(FoodEntry { id: r.get(0)?, name: r.get(1)?, protein: r.get(2)?, calories: r.get(3)? })
        })?
        .collect::<Result<_, _>>()?;
    Ok(out)
}

pub fn put_habit(c: &Connection, habit: &str, date: &str, status: Option<HabitStatus>) -> AppResult<()> {
    let _g = write_guard();
    touch_day(c, date)?;
    match status {
        None => c.execute(
            "DELETE FROM workouts_habit_log WHERE habit_id = ?1 AND date = ?2",
            params![habit, date],
        )?,
        Some(s) => c.execute(
            "INSERT INTO workouts_habit_log(habit_id, date, status) VALUES (?1,?2,?3)
             ON CONFLICT(habit_id, date) DO UPDATE SET status = excluded.status",
            params![habit, date, s.as_str()],
        )?,
    };
    Ok(())
}

pub fn put_weight(c: &Connection, date: &str, kg: f64) -> AppResult<()> {
    let _g = write_guard();
    c.execute(
        "INSERT INTO workouts_bodyweight(date, kg) VALUES (?1, ?2)
         ON CONFLICT(date) DO UPDATE SET kg = excluded.kg",
        params![date, kg],
    )?;
    Ok(())
}

pub fn put_swap(c: &Connection, key: &str, name: Option<(&str, &str)>) -> AppResult<()> {
    let _g = write_guard();
    match name {
        None => c.execute("DELETE FROM workouts_exercise_swap WHERE exercise_key = ?1", [key])?,
        Some((n, from)) => c.execute(
            "INSERT INTO workouts_exercise_swap(exercise_key, name, effective_from) VALUES (?1,?2,?3)
             ON CONFLICT(exercise_key) DO UPDATE SET name = excluded.name, effective_from = excluded.effective_from",
            params![key, n, from],
        )?,
    };
    Ok(())
}

/// Clears an off-plan meal; an eaten or skipped mark stays.
pub fn clear_meal_alt(c: &Connection, date: &str, meal: &str) -> AppResult<()> {
    let _g = write_guard();
    c.execute(
        "DELETE FROM workouts_meal_log WHERE date = ?1 AND meal_key = ?2 AND status = 'alt'",
        params![date, meal],
    )?;
    Ok(())
}

pub fn remove_food(c: &Connection, id: &str) -> AppResult<()> {
    let _g = write_guard();
    c.execute("DELETE FROM workouts_food_entry WHERE id = ?1", [id])?;
    Ok(())
}

pub fn delete_saved_food(c: &Connection, id: &str) -> AppResult<()> {
    let _g = write_guard();
    c.execute("DELETE FROM workouts_saved_food WHERE id = ?1", [id])?;
    Ok(())
}

pub fn delete_weight(c: &Connection, date: &str) -> AppResult<()> {
    let _g = write_guard();
    c.execute("DELETE FROM workouts_bodyweight WHERE date = ?1", [date])?;
    Ok(())
}
