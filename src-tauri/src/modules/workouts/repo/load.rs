//! Load the whole module state into a `Dataset` for the pure calculators.

use std::collections::BTreeMap;

use rusqlite::{params, Connection, OptionalExtension};

use super::{diet::load_diets, profile::load_profile, program::load_versions, settings};
use crate::core::error::AppResult;
use crate::modules::workouts::model::{
    Dataset, DayLog, FoodEntry, Habit, HabitStatus, MealState, PatternPool, PersistSwap,
    SetEntry, WeightEntry,
};

/// Sets are stored by index; a missing index becomes an empty entry.
fn place(arr: &mut Vec<SetEntry>, idx: i64, entry: SetEntry) {
    let i = idx.max(0) as usize;
    if arr.len() <= i {
        arr.resize(i + 1, SetEntry::default());
    }
    arr[i] = entry;
}

fn log_mut<'a>(logs: &'a mut BTreeMap<String, DayLog>, date: &str) -> &'a mut DayLog {
    logs.entry(date.to_string()).or_insert_with(|| DayLog::empty(date))
}

pub fn load_logs(c: &Connection) -> AppResult<BTreeMap<String, DayLog>> {
    let mut logs: BTreeMap<String, DayLog> = BTreeMap::new();

    let mut st = c.prepare("SELECT date, vacation, notes, sleep FROM workouts_day_log")?;
    let rows = st.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))
    })?;
    for row in rows {
        let (date, vacation, notes, sleep) = row?;
        let l = log_mut(&mut logs, &date);
        l.vacation = vacation;
        l.notes = notes;
        l.sleep = sleep;
    }

    let mut st = c.prepare(
        "SELECT date, exercise_key, idx, weight, reps, skipped FROM workouts_set_entry ORDER BY date, exercise_key, idx",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            SetEntry { weight: r.get(3)?, reps: r.get(4)?, skipped: r.get(5)? },
        ))
    })?;
    for row in rows {
        let (date, key, idx, entry) = row?;
        place(log_mut(&mut logs, &date).sets.entry(key).or_default(), idx, entry);
    }

    let mut st =
        c.prepare("SELECT date, exercise_key, skipped, note, variant, swap FROM workouts_exercise_log")?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, bool>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
        ))
    })?;
    for row in rows {
        let (date, key, skipped, note, variant, swap) = row?;
        let l = log_mut(&mut logs, &date);
        if skipped {
            l.skipped.insert(key.clone());
        }
        if !note.is_empty() {
            l.ex_notes.insert(key.clone(), note);
        }
        if !variant.is_empty() {
            l.variant.insert(key.clone(), variant);
        }
        if !swap.is_empty() {
            l.swaps.insert(key, swap);
        }
    }

    let mut st = c.prepare(
        "SELECT date, meal_key, status, alt_name, alt_protein, alt_calories FROM workouts_meal_log",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, Option<f64>>(4)?,
            r.get::<_, Option<f64>>(5)?,
        ))
    })?;
    for row in rows {
        let (date, key, status, name, protein, calories) = row?;
        let state = match status.as_str() {
            "eaten" => MealState::Eaten,
            "skipped" => MealState::Skipped,
            _ => MealState::Alt {
                alt: FoodEntry {
                    id: key.clone(),
                    name: name.unwrap_or_default(),
                    protein: protein.unwrap_or(0.0),
                    calories: calories.unwrap_or(0.0),
                },
            },
        };
        log_mut(&mut logs, &date).meals.insert(key, state);
    }

    let mut st = c.prepare(
        "SELECT date, id, name, protein, calories FROM workouts_food_entry ORDER BY date, position, rowid",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            FoodEntry { id: r.get(1)?, name: r.get(2)?, protein: r.get(3)?, calories: r.get(4)? },
        ))
    })?;
    for row in rows {
        let (date, f) = row?;
        log_mut(&mut logs, &date).extras.push(f);
    }

    let mut st = c.prepare("SELECT habit_id, date, status FROM workouts_habit_log")?;
    let rows = st.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
    })?;
    for row in rows {
        let (habit, date, status) = row?;
        if let Some(s) = HabitStatus::parse(&status) {
            log_mut(&mut logs, &date).habits.insert(habit, s);
        }
    }
    Ok(logs)
}

/// `calc::strength::last_session_sets` without loading the Dataset: the most
/// recent date before `before` where `exercise_key` has a set with reps that
/// isn't skipped, and that date's whole set list. Uses the
/// (exercise_key, date) index.
pub fn last_session_sets(c: &Connection, exercise_key: &str, before: &str) -> AppResult<Option<(String, Vec<SetEntry>)>> {
    let date: Option<String> = c
        .query_row(
            "SELECT date FROM workouts_set_entry
             WHERE exercise_key = ?1 AND date < ?2 AND reps IS NOT NULL AND NOT skipped
             ORDER BY date DESC LIMIT 1",
            params![exercise_key, before],
            |r| r.get(0),
        )
        .optional()?;
    let Some(date) = date else { return Ok(None) };
    let mut st = c.prepare(
        "SELECT idx, weight, reps, skipped FROM workouts_set_entry WHERE date = ?1 AND exercise_key = ?2 ORDER BY idx",
    )?;
    let rows = st.query_map(params![date, exercise_key], |r| {
        Ok((r.get::<_, i64>(0)?, SetEntry { weight: r.get(1)?, reps: r.get(2)?, skipped: r.get(3)? }))
    })?;
    let mut arr = Vec::new();
    for row in rows {
        let (idx, entry) = row?;
        place(&mut arr, idx, entry);
    }
    Ok(Some((date, arr)))
}

pub fn load_weights(c: &Connection) -> AppResult<Vec<WeightEntry>> {
    let mut st = c.prepare("SELECT date, kg FROM workouts_bodyweight ORDER BY date")?;
    let out = st
        .query_map([], |r| Ok(WeightEntry { date: r.get(0)?, kg: r.get(1)? }))?
        .collect::<Result<_, _>>()?;
    Ok(out)
}

pub fn load_pools(c: &Connection) -> AppResult<Vec<PatternPool>> {
    let mut st =
        c.prepare("SELECT id, label, step, pinned FROM workouts_pattern_pool ORDER BY position")?;
    let mut pools: Vec<PatternPool> = st
        .query_map([], |r| {
            Ok(PatternPool { id: r.get(0)?, label: r.get(1)?, step: r.get(2)?, pinned: r.get(3)?, pool: vec![] })
        })?
        .collect::<Result<_, _>>()?;
    let mut it =
        c.prepare("SELECT name FROM workouts_pattern_item WHERE pool_id = ?1 ORDER BY position")?;
    for p in &mut pools {
        p.pool = it.query_map([&p.id], |r| r.get(0))?.collect::<Result<_, _>>()?;
    }
    Ok(pools)
}

pub fn load_habits(c: &Connection) -> AppResult<Vec<Habit>> {
    let mut st = c.prepare(
        "SELECT id, name, detail, schedule, position, archived FROM workouts_habit ORDER BY position, id",
    )?;
    let out = st
        .query_map([], |r| {
            Ok(Habit {
                id: r.get(0)?,
                name: r.get(1)?,
                detail: r.get(2)?,
                schedule: r.get(3)?,
                position: r.get(4)?,
                archived: r.get(5)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(out)
}

pub fn load_swaps(c: &Connection) -> AppResult<Vec<(String, PersistSwap)>> {
    let mut st = c.prepare("SELECT exercise_key, name, effective_from FROM workouts_exercise_swap")?;
    let out = st
        .query_map([], |r| Ok((r.get(0)?, PersistSwap { name: r.get(1)?, from: r.get(2)? })))?
        .collect::<Result<_, _>>()?;
    Ok(out)
}

pub fn load_dataset(c: &Connection) -> AppResult<Dataset> {
    Ok(Dataset {
        versions: load_versions(c)?,
        diets: load_diets(c)?,
        pools: load_pools(c)?,
        logs: load_logs(c)?,
        weights: load_weights(c)?,
        swaps: load_swaps(c)?.into_iter().collect(),
        profile: load_profile(c)?,
        habits: load_habits(c)?,
        autofill: settings::get_bool(c, settings::AUTOFILL)?.unwrap_or(false),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::workouts::calc::strength;
    use crate::modules::workouts::model::{Exercise, LoadMode};
    use crate::modules::workouts::repo::logs::put_set;

    fn entry(weight: Option<f64>, reps: Option<i64>, skipped: bool) -> SetEntry {
        SetEntry { weight, reps, skipped }
    }

    #[test]
    fn the_narrow_last_session_matches_the_dataset_walk() {
        let c = crate::modules::test_conn();
        let k = "k";
        put_set(&c, "2026-10-05", k, 0, 3, &entry(Some(50.0), Some(8), false)).unwrap();
        put_set(&c, "2026-10-05", k, 2, 3, &entry(Some(55.0), Some(6), false)).unwrap();
        put_set(&c, "2026-10-12", k, 0, 3, &entry(None, None, true)).unwrap();
        put_set(&c, "2026-10-14", k, 0, 3, &entry(Some(50.0), Some(8), true)).unwrap();
        put_set(&c, "2026-10-19", k, 1, 3, &entry(Some(60.0), None, false)).unwrap();
        put_set(&c, "2026-10-20", "other", 0, 3, &entry(Some(20.0), Some(12), false)).unwrap();
        put_set(&c, "2026-10-26", k, 0, 3, &entry(Some(60.0), Some(5), false)).unwrap();
        put_set(&c, "2026-10-26", k, 1, 3, &entry(None, None, true)).unwrap();
        let data = load_dataset(&c).unwrap();
        let ex = Exercise {
            id: k.into(),
            name: String::new(),
            sets: 3,
            rep_low: 0,
            rep_high: 0,
            mode: LoadMode::Weighted,
            muscle: None,
            pattern: None,
            note: None,
            variants: vec![],
        };
        for before in ["2026-10-05", "2026-10-06", "2026-10-13", "2026-10-15", "2026-10-20", "2026-10-21", "2026-10-26", "2026-10-27", "2027-01-01"] {
            let walk = strength::last_session_sets(&data, &ex, before).map(|(d, a)| (d.to_string(), a.to_vec()));
            assert_eq!(last_session_sets(&c, k, before).unwrap(), walk, "before {before}");
        }
        let gap = last_session_sets(&c, k, "2026-10-26").unwrap().unwrap();
        assert_eq!(gap, ("2026-10-05".to_string(), vec![entry(Some(50.0), Some(8), false), SetEntry::default(), entry(Some(55.0), Some(6), false)]));
    }
}
