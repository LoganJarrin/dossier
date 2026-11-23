//! Logging sets. The program decides how many sets an exercise has, not a
//! possibly stale screen, so a write can never trim real sets away.

use rusqlite::Connection;

use crate::core::error::{AppError, AppResult};
use crate::modules::workouts::calc::program::program_at;
use crate::modules::workouts::model::{Exercise, LoadMode, SetEntry};
use crate::modules::workouts::repo::{load, logs, program};
use crate::modules::workouts::validate::{day, key, number};

pub const MAX_SETS: i64 = 20;

/// The exercise as the program on `date` has it, if it is in that program.
fn planned(c: &Connection, date: &str, exercise_key: &str) -> AppResult<Option<Exercise>> {
    let versions = program::load_versions(c)?;
    Ok(program_at(&versions, date).iter().flat_map(|d| d.exercises.iter()).find(|e| e.id == exercise_key).cloned())
}

fn logged_count(c: &Connection, date: &str, exercise_key: &str) -> AppResult<i64> {
    Ok(c.query_row(
        "SELECT COALESCE(MAX(idx) + 1, 0) FROM workouts_set_entry WHERE date = ?1 AND exercise_key = ?2",
        [date, exercise_key],
        |r| r.get(0),
    )?)
}

/// Write set `idx` (0-based) of an exercise on `date`. The list is kept to the
/// program's set count, grown to reach `idx`; an exercise the program doesn't
/// have keeps every set already logged. A skipped set carries no numbers.
pub fn log_set(c: &Connection, date: &str, exercise_key: &str, idx: i64, entry: &SetEntry) -> AppResult<()> {
    day(date)?;
    key(exercise_key, "Exercise key")?;
    if !(0..MAX_SETS).contains(&idx) {
        return Err(AppError::invalid("Set index must be within the exercise's 1–20 sets"));
    }
    if let Some(w) = entry.weight {
        number(w, 0.0, 2000.0, "Weight (kg)")?;
    }
    if let Some(r) = entry.reps {
        number(r as f64, 0.0, 1000.0, "Reps")?;
    }
    let entry = if entry.skipped { SetEntry { weight: None, reps: None, skipped: true } } else { entry.clone() };
    let count = match planned(c, date, exercise_key)? {
        Some(e) => e.sets,
        None => logged_count(c, date, exercise_key)?,
    }
    .max(idx + 1);
    logs::put_set(c, date, exercise_key, idx, count, &entry)
}

/// progress "fill from <date>": copy every set of the last session that had
/// reps, up to the exercise's set count. Returns how many sets were written.
/// `fallback_sets` counts the sets of an exercise the program doesn't have.
pub fn fill_from_last(c: &mut Connection, date: &str, exercise_key: &str, fallback_sets: i64) -> AppResult<i64> {
    day(date)?;
    key(exercise_key, "Exercise key")?;
    if !(1..=MAX_SETS).contains(&fallback_sets) {
        return Err(AppError::invalid("An exercise has 1–20 sets"));
    }
    let exercise = planned(c, date, exercise_key)?.unwrap_or_else(|| Exercise {
        id: exercise_key.to_string(),
        name: String::new(),
        sets: fallback_sets,
        rep_low: 0,
        rep_high: 0,
        mode: LoadMode::Weighted,
        muscle: None,
        pattern: None,
        note: None,
        variants: vec![],
    });
    let Some((_, sets)) = load::last_session_sets(c, exercise_key, date)? else { return Ok(0) };
    let tx = c.transaction()?;
    let mut n = 0;
    for (i, s) in sets.iter().enumerate().take(exercise.sets as usize) {
        if s.reps.is_some() {
            let e = SetEntry { weight: s.weight, reps: s.reps, skipped: false };
            logs::put_set(&tx, date, exercise_key, i as i64, exercise.sets, &e)?;
            n += 1;
        }
    }
    tx.commit()?;
    crate::modules::workouts::repo::cache::mark_changed();
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::workouts::seed::seed_if_empty;

    fn conn() -> Connection {
        let mut c = crate::modules::test_conn();
        seed_if_empty(&mut c, "2026-10-01").unwrap();
        c
    }

    fn rows(c: &Connection, date: &str, key: &str) -> i64 {
        c.query_row("SELECT COUNT(*) FROM workouts_set_entry WHERE date = ?1 AND exercise_key = ?2", [date, key], |r| r.get(0)).unwrap()
    }

    fn set(w: f64, r: i64) -> SetEntry {
        SetEntry { weight: Some(w), reps: Some(r), skipped: false }
    }

    #[test]
    fn the_program_sets_the_count_and_unknown_exercises_keep_their_sets() {
        let c = conn();
        let date = "2026-11-02"; // a Monday
        let ex = planned(&c, date, "mon-incline").unwrap().map(|e| (e.id, e.sets));
        let (key, sets) = ex.unwrap_or_else(|| {
            let p = program_at(&program::load_versions(&c).unwrap(), date).to_vec();
            let e = &p.iter().find(|d| d.id == "mon").unwrap().exercises[0];
            (e.id.clone(), e.sets)
        });
        for i in 0..sets {
            log_set(&c, date, &key, i, &set(60.0, 8)).unwrap();
        }
        log_set(&c, date, &key, 0, &set(62.5, 8)).unwrap();
        assert_eq!(rows(&c, date, &key), sets, "rewriting set 1 keeps the others");

        log_set(&c, date, "not-in-program", 3, &set(10.0, 10)).unwrap();
        log_set(&c, date, "not-in-program", 0, &set(10.0, 10)).unwrap();
        assert_eq!(rows(&c, date, "not-in-program"), 2, "an unplanned exercise is never trimmed");
        assert!(log_set(&c, date, &key, 20, &set(1.0, 1)).is_err());
        assert!(log_set(&c, date, &key, 0, &set(-1.0, 1)).is_err());
    }
}
