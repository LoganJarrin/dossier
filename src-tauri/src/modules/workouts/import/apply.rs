//! Write an `Imported` snapshot into the normalised tables (replace or merge).

use std::collections::{BTreeMap, HashMap};

use rusqlite::{params, Connection};
use serde::Serialize;

use super::parse::Imported;
use crate::core::error::AppResult;
use crate::modules::workouts::model::{DayLog, MealState, SetEntry, TrainingProfile};
use crate::modules::workouts::repo::cache::write_guard;
use crate::modules::workouts::repo::profile::{load_profile, save_profile};
use crate::modules::workouts::repo::{logs, program, settings};
use crate::modules::workouts::seed::{self, HABIT_CREATINE, HABIT_INCLINE};

/// Sets past this many per exercise in a backup are dropped.
const MAX_IMPORTED_SETS: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Replace,
    Merge,
}

impl Mode {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "replace" => Some(Mode::Replace),
            "merge" => Some(Mode::Merge),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Replace => "replace",
            Mode::Merge => "merge",
        }
    }
}

#[derive(Debug, Default, Serialize, Clone, PartialEq, specta::Type)]
#[serde(rename = "TrainingImportReport")]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub mode: String,
    /// table → rows written
    pub counts: BTreeMap<String, i64>,
    pub warnings: Vec<String>,
}

/// Clear one date's rows so the imported day replaces it whole.
fn clear_day(c: &Connection, date: &str) -> AppResult<()> {
    let _g = write_guard();
    for sql in [
        "DELETE FROM workouts_set_entry WHERE date = ?1",
        "DELETE FROM workouts_exercise_log WHERE date = ?1",
        "DELETE FROM workouts_meal_log WHERE date = ?1",
        "DELETE FROM workouts_food_entry WHERE date = ?1",
        "DELETE FROM workouts_day_log WHERE date = ?1",
    ] {
        c.execute(sql, [date])?;
    }
    c.execute(
        "DELETE FROM workouts_habit_log WHERE date = ?1 AND habit_id IN (?2, ?3)",
        params![date, HABIT_CREATINE, HABIT_INCLINE],
    )?;
    Ok(())
}

fn clear_all(c: &Connection) -> AppResult<()> {
    let _g = write_guard();
    for sql in [
        "DELETE FROM workouts_set_entry",
        "DELETE FROM workouts_exercise_log",
        "DELETE FROM workouts_meal_log",
        "DELETE FROM workouts_food_entry",
        "DELETE FROM workouts_day_log",
        "DELETE FROM workouts_exercise_swap",
        "DELETE FROM workouts_saved_food",
        "DELETE FROM workouts_bodyweight",
        "DELETE FROM workouts_rotation",
    ] {
        c.execute(sql, [])?;
    }
    c.execute(
        "DELETE FROM workouts_habit_log WHERE habit_id IN (?1, ?2)",
        params![HABIT_CREATINE, HABIT_INCLINE],
    )?;
    program::delete_all(c)
}

fn bump(counts: &mut BTreeMap<String, i64>, k: &str, n: i64) {
    *counts.entry(k.to_string()).or_insert(0) += n;
}

/// Insert one day's rows (the date must already be cleared).
pub fn write_day(c: &Connection, log: &DayLog, counts: &mut BTreeMap<String, i64>) -> AppResult<()> {
    let d = log.date.as_str();
    logs::put_day(c, d, log.vacation, &log.notes, &log.sleep)?;
    bump(counts, "days", 1);
    for (key, arr) in &log.sets {
        let kept = arr.len().min(MAX_IMPORTED_SETS) as i64;
        for (i, s) in arr.iter().enumerate().take(MAX_IMPORTED_SETS) {
            if s.weight.is_none() && s.reps.is_none() && !s.skipped {
                continue;
            }
            // A skipped set carries no numbers, as when skipped in the app.
            let entry = if s.skipped { SetEntry { weight: None, reps: None, skipped: true } } else { s.clone() };
            logs::put_set(c, d, key, i as i64, kept, &entry)?;
            bump(counts, "sets", 1);
        }
    }
    let mut keys: Vec<&String> = log
        .skipped
        .iter()
        .chain(log.ex_notes.keys())
        .chain(log.variant.keys())
        .chain(log.swaps.keys())
        .collect();
    keys.sort();
    keys.dedup();
    for k in keys {
        let text = |m: &HashMap<String, String>| m.get(k).cloned().unwrap_or_default();
        logs::put_exercise_log(c, d, k, log.skipped.contains(k), &text(&log.ex_notes), &text(&log.variant), &text(&log.swaps))?;
        bump(counts, "exerciseLogs", 1);
    }
    for (k, state) in &log.meals {
        match state {
            MealState::Eaten => logs::put_meal_status(c, d, k, Some("eaten"))?,
            MealState::Skipped => logs::put_meal_status(c, d, k, Some("skipped"))?,
            MealState::Alt { alt } => logs::put_meal_alt(c, d, k, alt)?,
        }
        bump(counts, "meals", 1);
    }
    for f in &log.extras {
        logs::add_food(c, d, f)?;
        bump(counts, "foods", 1);
    }
    for (h, s) in &log.habits {
        logs::put_habit(c, h, d, Some(*s))?;
        bump(counts, "habitLogs", 1);
    }
    Ok(())
}

/// startDate becomes "training since". Merge keeps the earlier of the local and
/// imported dates; replace takes the imported one. The gain target is imported.
fn write_profile(c: &Connection, imp: &Imported, mode: Mode, counts: &mut BTreeMap<String, i64>) -> AppResult<()> {
    let Some(p) = &imp.profile else { return Ok(()) };
    let since = match (mode, load_profile(c)?) {
        (Mode::Merge, Some(local)) if local.since < p.since => local.since,
        _ => p.since.clone(),
    };
    save_profile(c, &TrainingProfile { since, target_weekly_gain: p.target_weekly_gain })?;
    bump(counts, "profile", 1);
    Ok(())
}

/// Write everything in one transaction and record it in `workouts_import_log`.
pub fn apply(conn: &mut Connection, imp: &Imported, mode: Mode, source: &str) -> AppResult<ImportReport> {
    let _g = write_guard();
    let tx = conn.transaction()?;
    let mut counts: BTreeMap<String, i64> = BTreeMap::new();
    // creatine/cardio map onto these habits; recreate them if they were removed
    seed::ensure_backup_habits(&tx)?;
    if mode == Mode::Replace {
        clear_all(&tx)?;
    }
    for v in &imp.versions {
        program::put_version(&tx, &v.from, &v.program)?;
        bump(&mut counts, "programVersions", 1);
    }
    if !imp.versions.is_empty() {
        // The imported program replaces what past rotations renamed, so their
        // undo records no longer describe it.
        tx.execute("DELETE FROM workouts_rotation", [])?;
    }
    for log in imp.logs.values() {
        clear_day(&tx, &log.date)?;
        write_day(&tx, log, &mut counts)?;
    }
    for w in &imp.weights {
        logs::put_weight(&tx, &w.date, w.kg)?;
        bump(&mut counts, "bodyweight", 1);
    }
    for (k, s) in &imp.swaps {
        logs::put_swap(&tx, k, Some((s.name.as_str(), s.from.as_str())))?;
        bump(&mut counts, "swaps", 1);
    }
    for f in &imp.saved_foods {
        if logs::save_food(&tx, f)? {
            bump(&mut counts, "savedFoods", 1);
        }
    }
    write_profile(&tx, imp, mode, &mut counts)?;
    if let Some(a) = imp.autofill {
        settings::set(&tx, settings::AUTOFILL, &serde_json::Value::Bool(a))?;
    }
    let today = chrono::Local::now().date_naive().format("%Y-%m-%d").to_string();
    // A progress backup predates the current split, so re-apply it.
    crate::modules::workouts::program::split_update::apply_split_update(&tx, &today, true)?;
    tx.execute(
        "INSERT INTO workouts_import_log(source, mode, counts, warnings) VALUES (?1,?2,?3,?4)",
        params![source, mode.as_str(), serde_json::to_string(&counts)?, serde_json::to_string(&imp.warnings)?],
    )?;
    tx.commit()?;
    crate::modules::workouts::repo::cache::mark_changed();
    Ok(ImportReport { mode: mode.as_str().into(), counts, warnings: imp.warnings.clone() })
}
