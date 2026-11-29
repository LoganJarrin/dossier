//! The worktree's file tree as git sees it: tracked files plus untracked
//! ones that are not ignored, with their directories, capped.

use std::collections::HashSet;
use std::path::Path;

use serde::Serialize;

use crate::core::error::AppResult;
use crate::modules::agents::git;

pub const MAX_ENTRIES: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    File,
    Dir,
    /// Shown, but opened only when it resolves inside the worktree.
    Symlink,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    /// Relative to the worktree, `/`-separated.
    pub path: String,
    pub kind: EntryKind,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FileTree {
    pub entries: Vec<FileEntry>,
    /// More than [`MAX_ENTRIES`] entries; the rest are left out.
    pub truncated: bool,
}

/// Entries for `git ls-files -z` output: each listed path (deduplicated;
/// `kind_of` returns None for one deleted from the working tree), preceded
/// by its not-yet-listed parent directories, stopping at `cap`.
pub fn build(raw: &str, cap: usize, kind_of: impl Fn(&str) -> Option<EntryKind>) -> FileTree {
    let mut entries = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut truncated = false;
    'paths: for item in raw.split('\0').filter(|s| !s.is_empty()) {
        // `--others` lists an untracked nested repository as `dir/`.
        let (path, forced_dir) = match item.strip_suffix('/') {
            Some(p) => (p, true),
            None => (item, false),
        };
        if path.is_empty() || seen.contains(path) {
            continue;
        }
        let Some(kind) = (if forced_dir { Some(EntryKind::Dir) } else { kind_of(path) }) else { continue };
        let mut pending: Vec<FileEntry> = path
            .match_indices('/')
            .map(|(i, _)| &path[..i])
            .filter(|d| !seen.contains(*d))
            .map(|d| FileEntry { path: d.to_string(), kind: EntryKind::Dir })
            .collect();
        pending.push(FileEntry { path: path.to_string(), kind });
        for e in pending {
            if entries.len() >= cap {
                truncated = true;
                break 'paths;
            }
            seen.insert(e.path.clone());
            entries.push(e);
        }
    }
    FileTree { entries, truncated }
}

fn kind_on_disk(root: &Path, rel: &str) -> Option<EntryKind> {
    let meta = std::fs::symlink_metadata(root.join(rel)).ok()?;
    Some(if meta.file_type().is_symlink() {
        EntryKind::Symlink
    } else if meta.is_dir() {
        EntryKind::Dir
    } else {
        EntryKind::File
    })
}

/// The tree of a worktree root (already canonical).
pub async fn list(root: &Path) -> AppResult<FileTree> {
    let raw = git::git(root, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"]).await?;
    let root = root.to_path_buf();
    Ok(tokio::task::spawn_blocking(move || build(&raw, MAX_ENTRIES, |p| kind_on_disk(&root, p))).await?)
}
