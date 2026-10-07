//! First-run seeding from the personal config's `[workouts]`: program
//! versions, pattern pools, diet plans, habits and the training profile.

pub mod diet;
pub mod program;

use rusqlite::{params, Connection};

use crate::core::error::AppResult;
use crate::core::personal::Workouts;
use crate::modules::workouts::model::{PatternPool, TrainingProfile, DEFAULT_WEEKLY_GAIN};
use crate::modules::workouts::repo::cache::write_guard;
use crate::modules::workouts::repo::profile::save_profile;
use crate::modules::workouts::repo;

/// The habit ids a progress backup's `creatine` and `cardio` fields map onto.
pub const HABIT_CREATINE: &str = "creatine";
pub const HABIT_INCLINE: &str = "incline";

/// The training data the module reads: the personal config's `[workouts]`,
/// or in unit tests the invented `fixture.toml` beside this file, so tests do
/// not depend on the example config.
#[cfg(not(test))]
pub fn config() -> &'static Workouts {
    &crate::core::personal::get().workouts
}

#[cfg(test)]
pub fn config() -> &'static Workouts {
    static FIXTURE: std::sync::OnceLock<Workouts> = std::sync::OnceLock::new();
    FIXTURE.get_or_init(|| toml::from_str(include_str!("fixture.toml")).expect("seed/fixture.toml is a valid [workouts] table"))
}

/// Shown under the day's lifts.
pub fn cardio_note() -> &'static str {
    &config().cardio_note
}

/// Rotation pools by movement pattern.
pub fn pattern_pools(w: &Workouts) -> Vec<PatternPool> {
    w.pattern_pools
        .iter()
        .map(|p| PatternPool { id: p.id.clone(), label: p.label.clone(), pool: p.pool.clone(), step: p.step, pinned: p.pinned })
        .collect()
}

/// Add any configured habit that is missing; existing ones are left as they are.
fn ensure_habits_from(c: &Connection, w: &Workouts) -> AppResult<()> {
    let _g = write_guard();
    for (i, h) in w.habits.iter().enumerate() {
        c.execute(
            "INSERT OR IGNORE INTO workouts_habit(id, name, detail, schedule, position) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![h.id, h.name, h.detail, h.schedule, i as i64],
        )?;
    }
    Ok(())
}

/// The habits a backup's `creatine` and `cardio` fields are logged against:
/// the configured ones, plus a plain row for either id the config lacks.
pub fn ensure_backup_habits(c: &Connection) -> AppResult<()> {
    ensure_backup_habits_from(c, config())
}

pub(crate) fn ensure_backup_habits_from(c: &Connection, w: &Workouts) -> AppResult<()> {
    ensure_habits_from(c, w)?;
    let _g = write_guard();
    for (id, name, schedule) in [(HABIT_CREATINE, "Creatine", "daily"), (HABIT_INCLINE, "Cardio", "training")] {
        c.execute(
            "INSERT OR IGNORE INTO workouts_habit(id, name, detail, schedule, position)
             VALUES (?1, ?2, '', ?3, (SELECT COALESCE(MAX(position), -1) + 1 FROM workouts_habit))",
            params![id, name, schedule],
        )?;
    }
    Ok(())
}

fn count(c: &Connection, table: &str) -> AppResult<i64> {
    // table names are compile-time constants from this file, never user input
    Ok(c.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?)
}

/// Seed each table that is still empty from the config. Idempotent.
pub fn seed_if_empty(conn: &mut Connection, today: &str) -> AppResult<()> {
    seed_from(conn, today, config())
}

/// `seed_if_empty` from the given `[workouts]`.
pub fn seed_from(conn: &mut Connection, today: &str, w: &Workouts) -> AppResult<()> {
    let tx = conn.transaction()?;
    if count(&tx, "workouts_program_version")? == 0 {
        for v in program::versions(w) {
            repo::program::put_version(&tx, &v.from, &v.program)?;
        }
    }
    if count(&tx, "workouts_pattern_pool")? == 0 {
        let _g = write_guard();
        for (i, p) in pattern_pools(w).iter().enumerate() {
            tx.execute(
                "INSERT INTO workouts_pattern_pool(id, label, step, pinned, position) VALUES (?1,?2,?3,?4,?5)",
                params![p.id, p.label, p.step, p.pinned, i as i64],
            )?;
            for (j, name) in p.pool.iter().enumerate() {
                tx.execute(
                    "INSERT INTO workouts_pattern_item(pool_id, position, name) VALUES (?1,?2,?3)",
                    params![p.id, j as i64, name],
                )?;
            }
        }
    }
    if count(&tx, "workouts_diet_version")? == 0 {
        for d in diet::diet_versions(w) {
            repo::diet::put_diet_version(&tx, &d)?;
        }
    }
    if count(&tx, "workouts_habit")? == 0 {
        ensure_habits_from(&tx, w)?;
    }
    if count(&tx, "workouts_block")? == 0 {
        let target_weekly_gain = w.weekly_gain_target.unwrap_or(DEFAULT_WEEKLY_GAIN);
        save_profile(&tx, &TrainingProfile { since: today.to_string(), target_weekly_gain })?;
    }
    tx.commit()?;
    crate::modules::workouts::repo::cache::mark_changed();
    Ok(())
}
