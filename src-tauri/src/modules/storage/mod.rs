//! storage module: what fills the disk and what is safe to remove.
//!
//! A background-priority walk of the home folder (`scan`) builds a bounded
//! size tree and records *findings* recognised by `kinds`. The cached scan
//! lives in `storage_scans` (migration `storage_001_scans`). At view time
//! `recommend` turns findings into Safe / Review recommendations with the
//! `rules` catalog, and `script` writes the commands. "Clean up selected"
//! (`clean`, `clean_item`) runs the chosen items one by one after a confirm:
//! allowlisted tool commands (`tools`, run by `exec` without a shell), moves
//! to the Trash and `git worktree remove`, every path checked by `guard`.
//! Folders macOS guards with privacy prompts are never scanned unless the
//! owner opts in (`privacy`).
//! Chrome's old update copies, outside home, are found by `chrome_clones`,
//! offered as a Safe item and deleted monthly by `chrome_cleanup`.
//!
//! Events: `storage://progress` (bytes, files, current folder),
//! `storage://updated` (a scan finished, was cancelled or failed) and
//! `storage://clean-progress` (one item of a cleanup run).
//! See docs/ARCHITECTURE.md.

pub mod category;
pub mod chrome_cleanup;
pub mod chrome_clones;
pub mod clean;
pub mod clean_item;
pub mod commands;
pub mod exec;
pub mod fsmeta;
pub mod guard;
pub mod kinds;
pub mod model;
pub mod privacy;
pub mod recommend;
pub mod rules;
pub mod run;
pub mod scan;
pub mod script;
pub mod store;
pub mod tools;
pub mod tree;
pub mod worktrees;

use tauri::{AppHandle, Manager};

use crate::core::db::{Db, Migration};

pub use run::StorageState;

pub const MIGRATIONS: &[Migration] = &[Migration {
    name: "storage_001_scans",
    sql: "CREATE TABLE storage_scans (
            id INTEGER PRIMARY KEY,
            started_at TEXT NOT NULL,
            finished_at TEXT NOT NULL,
            root TEXT NOT NULL,
            scanned_bytes INTEGER NOT NULL,
            files INTEGER NOT NULL,
            unreadable INTEGER NOT NULL DEFAULT 0,
            tree_json TEXT NOT NULL,       -- TreeNode
            findings_json TEXT NOT NULL    -- Vec<Finding>
          );",
}];

/// Register state and start the low-space auto-rescan check and the
/// monthly Chrome cleanup.
pub fn setup(app: &AppHandle, db: Db) {
    app.manage(StorageState::default());
    chrome_cleanup::spawn_schedule(app.clone(), db.clone());
    run::spawn_schedule(app.clone(), db);
}
