//! The configured split updates (`[[workouts.split_updates]]`), applied to the
//! program in effect today (as a version dated today, so past versions and
//! logged history stay intact). Each runs once on launch, and again after
//! every import, because a backup brings back an older split.
//!
//! An update's cut (by pattern or name) is checked on every launch and after
//! every import, so neither a backup nor the update brings a cut lift back;
//! its logged history stays.

use rusqlite::{params, Connection};
use serde_json::Value;

use crate::core::error::AppResult;
use crate::core::personal::SplitUpdate;
use crate::modules::workouts::calc::program::program_at;
use crate::modules::workouts::model::{Exercise, WorkoutDay};
use crate::modules::workouts::names::norm_name;
use crate::modules::workouts::seed;

use super::edit_today;
use crate::modules::workouts::repo::cache::write_guard;
use crate::modules::workouts::repo::program::load_versions;
use crate::modules::workouts::repo::settings;

/// The settings key recording that `u` ran.
pub fn applied_key(u: &SplitUpdate) -> String {
    format!("split_update_{}", u.date.replace('-', "_"))
}

pub fn is_cut(u: &SplitUpdate, e: &Exercise) -> bool {
    e.pattern.as_deref().is_some_and(|p| u.cut_patterns.iter().any(|c| c == p))
        || u.cut_names.iter().any(|n| norm_name(n) == norm_name(&e.name))
}

fn update_exercise(u: &SplitUpdate, day: &str, e: Exercise) -> Exercise {
    u.changes.iter().fold(e, |e, c| {
        if norm_name(&c.name) != norm_name(&e.name) || c.day.as_deref().is_some_and(|d| d != day) {
            return e;
        }
        Exercise {
            name: c.rename.clone().unwrap_or(e.name),
            sets: c.sets.unwrap_or(e.sets),
            rep_low: c.rep_low.unwrap_or(e.rep_low),
            rep_high: c.rep_high.unwrap_or(e.rep_high),
            note: c.note.clone().or(e.note),
            ..e
        }
    })
}

fn update(program: Vec<WorkoutDay>, u: &SplitUpdate) -> Vec<WorkoutDay> {
    without_cut(program, u)
        .into_iter()
        .map(|d| {
            let exercises = d.exercises.into_iter().map(|e| update_exercise(u, &d.id, e)).collect();
            WorkoutDay { exercises, ..d }
        })
        .collect()
}

/// The split with every update applied in order. Idempotent.
pub fn updated(program: Vec<WorkoutDay>, updates: &[SplitUpdate]) -> Vec<WorkoutDay> {
    updates.iter().fold(program, update)
}

pub fn without_cut(program: Vec<WorkoutDay>, u: &SplitUpdate) -> Vec<WorkoutDay> {
    program
        .into_iter()
        .map(|mut d| {
            d.exercises.retain(|e| !is_cut(u, e));
            d
        })
        .collect()
}

/// Remove the cut lifts from today's program; a no-op when none is there.
fn cut(c: &Connection, today: &str, u: &SplitUpdate) -> AppResult<bool> {
    let present = program_at(&load_versions(c)?, today).iter().any(|d| d.exercises.iter().any(|e| is_cut(u, e)));
    if present {
        edit_today(c, today, |p| Ok(without_cut(p, u)))?;
    }
    Ok(present)
}

/// Replace a pool's lifts. A config without that pool has nothing to update
/// (and its items would break the foreign key).
fn set_pool(c: &Connection, pool_id: &str, names: &[String]) -> AppResult<()> {
    let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM workouts_pattern_pool WHERE id = ?1)", [pool_id], |r| r.get(0))?;
    if !exists {
        return Ok(());
    }
    let _g = write_guard();
    c.execute("DELETE FROM workouts_pattern_item WHERE pool_id = ?1", [pool_id])?;
    for (i, name) in names.iter().enumerate() {
        c.execute(
            "INSERT INTO workouts_pattern_item(pool_id, position, name) VALUES (?1,?2,?3)",
            params![pool_id, i as i64, name],
        )?;
    }
    Ok(())
}

fn apply_one(c: &Connection, today: &str, force: bool, u: &SplitUpdate) -> AppResult<bool> {
    let key = applied_key(u);
    if !force && settings::get_bool(c, &key)? == Some(true) {
        return cut(c, today, u);
    }
    let current = program_at(&load_versions(c)?, today).to_vec();
    let next = update(current.clone(), u);
    let changed = next != current;
    if changed {
        edit_today(c, today, |p| Ok(update(p, u)))?;
    }
    for p in &u.pools {
        set_pool(c, &p.id, &p.pool)?;
    }
    settings::set(c, &key, &Value::Bool(true))?;
    Ok(changed)
}

/// Apply the configured updates to today's program and the pools. `force`
/// re-applies them after an import; otherwise each runs only once. The cuts
/// are checked every time. Returns whether the program changed.
pub fn apply_split_update(c: &Connection, today: &str, force: bool) -> AppResult<bool> {
    apply_updates(c, today, force, &seed::config().split_updates)
}

pub fn apply_updates(c: &Connection, today: &str, force: bool, updates: &[SplitUpdate]) -> AppResult<bool> {
    let mut changed = false;
    for u in updates {
        changed |= apply_one(c, today, force, u)?;
    }
    Ok(changed)
}

#[cfg(test)]
#[path = "split_update_tests.rs"]
mod tests;
