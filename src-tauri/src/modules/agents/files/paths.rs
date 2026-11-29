//! The one gate for a path the webview names inside a worktree: it must be
//! relative, plain (no `..`), and still inside the worktree once every
//! symlink is resolved.

use std::path::{Component, Path, PathBuf};

use crate::core::error::{AppError, AppResult};

const MAX_REL: usize = 4096;

/// Lexical check before touching the disk.
pub fn check_relative(rel: &str) -> AppResult<&Path> {
    if rel.is_empty() || rel.len() > MAX_REL || rel.contains('\0') {
        return Err(AppError::invalid("that is not a file path"));
    }
    let p = Path::new(rel);
    if !p.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(AppError::invalid("only paths inside the worktree can be opened"));
    }
    Ok(p)
}

/// `root/rel` with symlinks resolved, refused unless it stays inside the
/// (resolved) root.
pub fn resolve(root: &Path, rel: &str) -> AppResult<PathBuf> {
    let rel = check_relative(rel)?;
    let root = root.canonicalize().map_err(|_| AppError::invalid("the thread's worktree no longer exists"))?;
    let full = root.join(rel).canonicalize().map_err(|_| AppError::not_found("that file"))?;
    if !full.starts_with(&root) {
        return Err(AppError::invalid("that path leads outside the worktree"));
    }
    Ok(full)
}
