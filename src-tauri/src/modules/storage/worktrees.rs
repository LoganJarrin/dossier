//! Folders under `~/worktrees`: which repository each belongs to, whether
//! its branch is merged and clean, and whether a Dossier thread still uses
//! it. Removal goes through `git worktree remove` (never `--force`) and is
//! refused for live threads and unmerged or dirty worktrees. Not
//! `agents::worktrees::remove`: that one needs a Dossier repo row and judges
//! "merged" by commits ahead, while these folders may belong to any repo.

use std::collections::HashSet;
use std::path::Path;

use rusqlite::Connection;

use super::model::{Finding, WorktreeMeta};
use super::rules::Ctx;
use crate::core::error::{AppError, AppResult};
use crate::modules::agents::git::{git, read_default_branch};
use crate::modules::agents::queries as agents_queries;

/// `gitdir: /Users/o/dossier/.git/worktrees/x` → `/Users/o/dossier`.
pub fn repo_from_gitfile(content: &str) -> Option<String> {
    let dir = content.lines().find_map(|l| l.trim().strip_prefix("gitdir:"))?.trim();
    let (repo, _) = dir.split_once("/.git/worktrees/")?;
    (!repo.is_empty() && repo.starts_with('/')).then(|| repo.to_string())
}

/// Thread worktree paths that are open (not archived) and live (a run
/// queued, working or paused, which comes back to it).
pub fn thread_sets(c: &Connection) -> AppResult<(HashSet<String>, HashSet<String>)> {
    Ok((agents_queries::open_worktrees(c)?, agents_queries::live_worktrees(c)?))
}

/// Worktree paths whose Dossier PR was merged.
pub fn merged_pr_paths(c: &Connection) -> AppResult<HashSet<String>> {
    agents_queries::merged_pr_worktrees(c)
}

pub fn ctx(c: &Connection, now: i64) -> AppResult<Ctx> {
    let (open_worktrees, live_worktrees) = thread_sets(c)?;
    Ok(Ctx { now, open_worktrees, live_worktrees })
}

/// Git facts for one worktree folder, or `None` when it is not a worktree.
pub async fn describe(path: &str, merged_prs: &HashSet<String>) -> Option<WorktreeMeta> {
    let dir = Path::new(path);
    let gitfile = tokio::fs::read_to_string(dir.join(".git")).await.ok()?;
    let repo = repo_from_gitfile(&gitfile)?;
    let branch = git(dir, &["rev-parse", "--abbrev-ref", "HEAD"]).await.ok().filter(|b| b != "HEAD");
    let dirty = git(dir, &["status", "--porcelain"]).await.map(|s| !s.trim().is_empty()).unwrap_or(true);
    let default = read_default_branch(Path::new(&repo)).await;
    let ancestor = git(dir, &["merge-base", "--is-ancestor", "HEAD", &default]).await.is_ok();
    Some(WorktreeMeta { repo, branch, merged: ancestor || merged_prs.contains(path), dirty })
}

/// Fill in `worktree` for every worktree finding (after the walk).
pub async fn enrich(findings: Vec<Finding>, merged_prs: &HashSet<String>) -> Vec<Finding> {
    let mut out = Vec::with_capacity(findings.len());
    for f in findings {
        if f.kind == "worktree" {
            let meta = describe(&f.path, merged_prs).await;
            out.push(Finding { worktree: meta, ..f });
        } else {
            out.push(f);
        }
    }
    out
}

/// Remove one worktree after checking everything again, now.
pub async fn remove(path: &str, live: bool, merged_prs: &HashSet<String>) -> AppResult<()> {
    if live {
        return Err(AppError::Conflict("An agent is still working in that worktree.".into()));
    }
    let meta = describe(path, merged_prs)
        .await
        .ok_or_else(|| AppError::invalid(format!("{path} is not a git worktree.")))?;
    if meta.dirty {
        return Err(AppError::Conflict(format!("{path} has uncommitted changes.")));
    }
    if !meta.merged {
        return Err(AppError::Conflict(format!("The branch in {path} is not merged.")));
    }
    let repo = Path::new(&meta.repo);
    git(repo, &["worktree", "remove", path]).await?;
    git(repo, &["worktree", "prune"]).await.ok();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gitfile_parsing() {
        assert_eq!(
            repo_from_gitfile("gitdir: /Users/o/dossier/.git/worktrees/dossier-x\n").as_deref(),
            Some("/Users/o/dossier")
        );
        assert_eq!(repo_from_gitfile("gitdir: /Users/o/dossier/.git"), None, "a submodule or main checkout");
        assert_eq!(repo_from_gitfile("hello"), None);
        assert_eq!(repo_from_gitfile("gitdir: relative/.git/worktrees/x"), None);
    }

    #[test]
    fn thread_sets_from_the_agents_tables() {
        let db = crate::modules::test_db();
        db.with(|c| {
            c.execute(
                "INSERT INTO agents_repos (id, name, path, default_branch) VALUES (1, 'd', '/r', 'main')",
                [],
            )?;
            for (id, wt, archived) in [("a", "/w/a", 0), ("b", "/w/b", 1)] {
                crate::modules::agents::testkit::Thread { id, title: "t", worktree: wt, permission_mode: "default", archived: archived != 0, ..Default::default() }.insert(c)?;
            }
            c.execute("INSERT INTO agents_runs (thread_id, prompt, state) VALUES ('a', 'p', 'working')", [])?;
            c.execute("INSERT INTO agents_runs (thread_id, prompt, state) VALUES ('b', 'p', 'paused_limit')", [])?;
            let (open, live) = thread_sets(c)?;
            assert!(open.contains("/w/a") && !open.contains("/w/b"));
            assert_eq!(live.len(), 2, "a run paused by a usage limit still needs its worktree");
            assert!(live.contains("/w/a") && live.contains("/w/b"));
            assert!(merged_pr_paths(c)?.is_empty());
            Ok(())
        })
        .unwrap();
    }
}
