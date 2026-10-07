//! home module: the Daily Brief on Home, the Weekly Review and universal ⌘K
//! search. It reads other modules only through their query, summary and
//! `search` functions, never their tables; its only table is
//! `home_weekly_reviews`, the per-week reflection and cached summary.
//! Commands are named `home_*`.
//! See docs/ARCHITECTURE.md.

pub mod brief;
mod brief_sources;
pub mod commands;
pub mod commands_week;
mod focus;
pub mod search;
mod settings;
pub mod week;
mod week_agents;
mod week_reflection;
mod week_sources;

#[cfg(test)]
mod tests_brief;
#[cfg(test)]
mod tests_search;
#[cfg(test)]
mod tests_week;

use crate::core::db::Migration;

pub use settings::SETTINGS_KEY as BRIEF_SETTINGS_KEY;

/// 001: indexes that keep the brief and search cheap. `IF NOT EXISTS` only:
/// they sit on other modules' tables, which may add the same index later.
/// 002: the Weekly Review's reflection, one row per Monday (`YYYY-MM-DD`).
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        name: "home_001_search_indexes",
        sql: "CREATE INDEX IF NOT EXISTS home_agents_threads_state ON agents_threads(state, archived);
          CREATE INDEX IF NOT EXISTS home_notes_comments_updated ON notes_comments(updated_at);
          CREATE INDEX IF NOT EXISTS home_study_courses_name ON study_courses(name);",
    },
    Migration {
        name: "home_002_weekly_reviews",
        sql: "CREATE TABLE home_weekly_reviews (
                week_start TEXT PRIMARY KEY,
                went_well TEXT NOT NULL DEFAULT '',
                slipped TEXT NOT NULL DEFAULT '',
                focus TEXT NOT NULL DEFAULT '',
                summary TEXT,
                summary_at TEXT,
                updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
              );",
    },
];

