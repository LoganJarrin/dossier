//! Per-file unified diffs of a thread's worktree against its base.

use std::path::Path;

use tauri::State;

use crate::core::error::AppResult;
use crate::core::AppState;

use super::git::git;
use super::model::FileDiff;
use super::store;

const MAX_PATCH_BYTES: usize = 200_000;
const MAX_TOTAL_BYTES: usize = 3_000_000;

/// Split `git diff` output into per-file patches with status and counts.
pub fn parse_unified(diff: &str) -> Vec<FileDiff> {
    let mut out: Vec<FileDiff> = Vec::new();
    let mut total = 0usize;
    for chunk in diff.split("\ndiff --git ") {
        let chunk = chunk.strip_prefix("diff --git ").unwrap_or(chunk);
        if chunk.trim().is_empty() {
            continue;
        }
        let text = format!("diff --git {chunk}");
        let mut lines = text.lines();
        let header = lines.next().unwrap_or("");
        let (a, b) = header_paths(header);
        let mut status = "modified".to_string();
        let mut binary = false;
        let (mut ins, mut del) = (0i64, 0i64);
        for l in text.lines() {
            if l.starts_with("new file mode") {
                status = "added".into();
            } else if l.starts_with("deleted file mode") {
                status = "deleted".into();
            } else if l.starts_with("rename from") {
                status = "renamed".into();
            } else if l.starts_with("Binary files") {
                binary = true;
            } else if l.starts_with('+') && !l.starts_with("+++") {
                ins += 1;
            } else if l.starts_with('-') && !l.starts_with("---") {
                del += 1;
            }
        }
        let truncated = text.len() > MAX_PATCH_BYTES || total > MAX_TOTAL_BYTES;
        let patch = if truncated || binary {
            String::new()
        } else {
            total += text.len();
            text.clone()
        };
        out.push(FileDiff {
            path: b.clone(),
            old_path: if a != b { Some(a) } else { None },
            status,
            patch,
            binary,
            truncated,
            insertions: ins,
            deletions: del,
        });
    }
    out
}

/// `diff --git a/x b/y` → ("x", "y"). Handles quoted paths loosely.
fn header_paths(header: &str) -> (String, String) {
    let rest = header.strip_prefix("diff --git ").unwrap_or(header);
    let mut parts = rest.splitn(2, " b/");
    let a = parts.next().unwrap_or("").trim_start_matches("a/").trim_matches('"').to_string();
    let b = parts.next().unwrap_or(&a).trim_matches('"').to_string();
    (a, b)
}

/// Build a patch for an untracked file so new, uncommitted files appear too.
fn untracked_patch(dir: &Path, rel: &str) -> FileDiff {
    let full = dir.join(rel);
    let meta_len = std::fs::metadata(&full).map(|m| m.len() as usize).unwrap_or(0);
    let bytes = std::fs::read(&full).unwrap_or_default();
    let binary = bytes.iter().take(8000).any(|b| *b == 0);
    let truncated = meta_len > MAX_PATCH_BYTES;
    let mut patch = String::new();
    let mut ins = 0;
    if !binary && !truncated {
        let text = String::from_utf8_lossy(&bytes);
        ins = text.lines().count() as i64;
        patch.push_str(&format!("diff --git a/{rel} b/{rel}\nnew file mode 100644\n--- /dev/null\n+++ b/{rel}\n@@ -0,0 +1,{ins} @@\n"));
        for l in text.lines() {
            patch.push('+');
            patch.push_str(l);
            patch.push('\n');
        }
    }
    FileDiff { path: rel.to_string(), old_path: None, status: "untracked".into(), patch, binary, truncated, insertions: ins, deletions: 0 }
}

fn diff_args<'a>(ignore_whitespace: bool) -> Vec<&'a str> {
    let mut args = vec!["diff", "--no-color", "--no-ext-diff"];
    if ignore_whitespace {
        args.push("-w");
    }
    args
}

/// With `-w`, git still prints a header for a file whose only changes were
/// whitespace; such a file has no hunks and is not a change worth showing.
fn drop_whitespace_only(files: &mut Vec<FileDiff>) {
    files.retain(|f| f.binary || f.truncated || f.status != "modified" || f.patch.contains("\n@@"));
}

/// `base` against the working tree, plus untracked files.
pub async fn worktree_diff(dir: &Path, base: &str, ignore_whitespace: bool) -> AppResult<Vec<FileDiff>> {
    let mut args = diff_args(ignore_whitespace);
    args.extend([base, "--"]);
    let raw = git(dir, &args).await?;
    let mut files = parse_unified(&raw);
    if ignore_whitespace {
        drop_whitespace_only(&mut files);
    }
    let status = git(dir, &["status", "--porcelain", "--untracked-files=all"]).await.unwrap_or_default();
    for line in status.lines() {
        if let Some(rel) = line.strip_prefix("?? ") {
            files.push(untracked_patch(dir, rel.trim()));
        }
    }
    Ok(files)
}

/// Two commits (or trees) against each other.
pub async fn tree_diff(dir: &Path, from: &str, to: &str, ignore_whitespace: bool) -> AppResult<Vec<FileDiff>> {
    let mut args = diff_args(ignore_whitespace);
    args.extend([from, to, "--"]);
    let raw = git(dir, &args).await?;
    let mut files = parse_unified(&raw);
    if ignore_whitespace {
        drop_whitespace_only(&mut files);
    }
    Ok(files)
}

/// The branch's work since it left `base_ref`, including uncommitted files.
pub async fn branch_diff(dir: &Path, base_ref: &str, ignore_whitespace: bool) -> AppResult<Vec<FileDiff>> {
    let base = git(dir, &["merge-base", base_ref, "HEAD"]).await.unwrap_or_else(|_| base_ref.to_string());
    worktree_diff(dir, &base, ignore_whitespace).await
}

pub async fn thread_diff(dir: &Path, base_ref: &str) -> AppResult<Vec<FileDiff>> {
    branch_diff(dir, base_ref, false).await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_thread_diff(state: State<'_, AppState>, thread_id: String) -> AppResult<Vec<FileDiff>> {
    let thread = state.db.call(move |c| store::get_thread(c, &thread_id)).await?;
    let dir = Path::new(&thread.worktree_path);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    thread_diff(dir, &thread.base_ref).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_files_and_counts() {
        let d = "diff --git a/src/a.rs b/src/a.rs\nindex 1..2 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,2 +1,2 @@\n-old\n+new\n context\ndiff --git a/new.txt b/new.txt\nnew file mode 100644\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1 @@\n+hello\ndiff --git a/img.png b/img.png\nBinary files /dev/null and b/img.png differ\n";
        let v = parse_unified(d);
        assert_eq!(v.len(), 3);
        assert_eq!(v[0].path, "src/a.rs");
        assert_eq!((v[0].insertions, v[0].deletions), (1, 1));
        assert_eq!(v[1].status, "added");
        assert!(v[2].binary);
        assert!(v[0].patch.starts_with("diff --git"));
    }

    #[test]
    fn whitespace_only_files_are_dropped() {
        let d = "diff --git a/a.rs b/a.rs\nindex 1..2 100644\ndiff --git a/b.rs b/b.rs\nindex 1..2 100644\n--- a/b.rs\n+++ b/b.rs\n@@ -1 +1 @@\n-x\n+y\ndiff --git a/c.png b/c.png\nBinary files a/c.png and b/c.png differ\n";
        let mut v = parse_unified(d);
        drop_whitespace_only(&mut v);
        assert_eq!(v.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), vec!["b.rs", "c.png"]);
    }

    #[test]
    fn rename_header() {
        assert_eq!(header_paths("diff --git a/old.rs b/new.rs"), ("old.rs".into(), "new.rs".into()));
        assert!(parse_unified("").is_empty());
    }
}
