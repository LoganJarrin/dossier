//! The thread page's Files tab: the worktree's tree (git's view: tracked
//! plus untracked-not-ignored, capped at 20k entries) and a read-only file
//! viewer. Every path the webview names goes through `paths::resolve`.
//!
//! Layout: `paths` (the containment gate), `list` (tree), `read` (one file:
//! text, image or binary) and `commands`.

pub mod commands;
pub mod list;
pub mod paths;
pub mod read;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::modules::agents::{gh, store};

/// The thread's worktree, resolved.
pub async fn worktree_root(db: &Db, thread_id: &str) -> AppResult<PathBuf> {
    gh::check_thread_id(thread_id)?;
    let tid = thread_id.to_string();
    let thread = db.call(move |c| store::get_thread(c, &tid)).await?;
    PathBuf::from(&thread.worktree_path)
        .canonicalize()
        .ok()
        .filter(|p| p.is_dir())
        .ok_or_else(|| AppError::invalid("the thread's worktree no longer exists"))
}
