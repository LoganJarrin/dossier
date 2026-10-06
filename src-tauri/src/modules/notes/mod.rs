//! notes module. Owns its tables (migrations named `notes_NNN_*`) and commands
//! (named `notes_*`). See docs/ARCHITECTURE.md.
//!
//! Pages are Notion-style documents (BlockNote JSON plus a plain-text
//! projection that feeds an FTS5 index). Comments are threaded annotations on
//! any target in the app (`agents.run` + id, `notes.page` + id, …).

pub mod activity;
pub mod append;
pub mod commands;
mod comments;
pub mod doc;
pub mod pages;
mod schema;
pub(crate) mod search;
mod targets;
mod validate;

#[cfg(test)]
mod tests;

use crate::core::db::Migration;

pub const MIGRATIONS: &[Migration] = &[
    Migration { name: "notes_001_pages", sql: schema::PAGES_001 },
    Migration { name: "notes_002_comments", sql: schema::COMMENTS_002 },
    Migration { name: "notes_003_trash_batch", sql: schema::TRASH_BATCH_003 },
];
