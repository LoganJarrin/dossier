//! workouts module ("Training" in the UI): a local-first port of ~/progress.
//! Owns its tables (migrations named `workouts_NNN_*`) and commands (named
//! `workouts_*`). See docs/ARCHITECTURE.md.

pub mod calc;
pub mod commands;
pub mod export;
pub mod import;
pub mod log;
pub mod migrations;
pub mod model;
pub mod names;
pub mod program;
pub mod repo;
pub mod search;
pub mod seed;
pub mod validate;
pub mod view;

pub use migrations::MIGRATIONS;

use crate::core::db::Db;
use crate::core::error::AppResult;

/// Seed the configured split, pattern pools, diet plans, habits and the training profile
/// into any table that is still empty. Safe to call on every launch.
pub fn setup(db: &Db) -> AppResult<()> {
    let today = chrono::Local::now().date_naive().format("%Y-%m-%d").to_string();
    db.with(|c| {
        seed::seed_if_empty(c, &today)?;
        // All or nothing: a crash part-way can't leave a half-written program.
        let tx = c.transaction()?;
        program::split_update::apply_split_update(&tx, &today, false)?;
        tx.commit()?;
        crate::modules::workouts::repo::cache::mark_changed();
        Ok(())
    })
}
