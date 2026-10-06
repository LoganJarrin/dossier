//! Worktree lifecycle: `~/worktrees/<repo>-<slug>` on branch `dossier/<slug>`.
//! Dossier never edits files in the main checkout; the one change it may make
//! there is auto-pull's fast-forward of a clean default branch (auto_pull.rs,
//! per repo, off by default).

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::OptionalExtension;
use tauri::State;

use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

use super::git::git;
use super::model::{Repo, WorktreeInfo};
use super::repos;

/// Turn a title into a short branch-safe slug (`fix-login-bug`).
pub fn slugify(title: &str) -> String {
    let mut out = String::new();
    let mut last_dash = true;
    for ch in title.chars().flat_map(|c| c.to_lowercase()) {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
        if out.len() >= 32 {
            break;
        }
    }
    let s = out.trim_matches('-').to_string();
    if s.is_empty() { "task".into() } else { s }
}

/// Append a short random suffix so two tasks with the same title never collide.
pub fn unique_slug(title: &str, suffix: &str) -> String {
    format!("{}-{}", slugify(title), suffix)
}

pub fn worktree_path(repo_name: &str, slug: &str) -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/")).join("worktrees").join(format!("{repo_name}-{slug}"))
}

pub fn branch_name(slug: &str) -> String {
    format!("dossier/{slug}")
}

/// Create the worktree and branch from `base` (a branch, full ref or SHA),
/// then run the repo's setup script inside it. The new branch never tracks
/// `base`, so a push can't land on the branch it started from.
pub async fn create(repo: &Repo, slug: &str, base: &str) -> AppResult<(PathBuf, String)> {
    let path = worktree_path(&repo.name, slug);
    if path.exists() {
        return Err(AppError::Conflict(format!("{} already exists", path.display())));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let branch = branch_name(slug);
    let path_s = path.to_string_lossy().to_string();
    git(repos::repo_dir(repo), &["worktree", "add", "--no-track", "-b", &branch, &path_s, base]).await?;
    run_setup(repo, &path).await;
    Ok((path, branch))
}

/// The repo's setup script inside a new worktree; a failure is logged.
pub async fn run_setup(repo: &Repo, path: &Path) {
    if !repo.setup_script.trim().is_empty() {
        let script = repo.setup_script.clone();
        if let Err(e) = crate::core::proc::run("sh", path, &["-c", &script], Duration::from_secs(600)).await {
            log::warn!("setup script for {} failed: {e}", repo.name);
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PorcelainEntry {
    pub path: String,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub bare: bool,
}

/// Parse `git worktree list --porcelain` blocks.
pub fn parse_worktree_list(s: &str) -> Vec<PorcelainEntry> {
    let mut out = Vec::new();
    for block in s.split("\n\n") {
        let mut e = PorcelainEntry { path: String::new(), head: None, branch: None, bare: false };
        for line in block.lines() {
            if let Some(p) = line.strip_prefix("worktree ") {
                e.path = p.to_string();
            } else if let Some(h) = line.strip_prefix("HEAD ") {
                e.head = Some(h.to_string());
            } else if let Some(b) = line.strip_prefix("branch ") {
                e.branch = Some(b.strip_prefix("refs/heads/").unwrap_or(b).to_string());
            } else if line == "bare" {
                e.bare = true;
            }
        }
        if !e.path.is_empty() {
            out.push(e);
        }
    }
    out
}

/// `git rev-list --left-right --count base...HEAD` → (behind, ahead).
pub fn parse_left_right(s: &str) -> (i64, i64) {
    let mut it = s.split_whitespace();
    let behind = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let ahead = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    (behind, ahead)
}

async fn describe(repo: &Repo, e: &PorcelainEntry, is_main: bool) -> WorktreeInfo {
    let dir = Path::new(&e.path);
    let (behind, ahead) = if is_main {
        (0, 0)
    } else {
        let range = format!("{}...HEAD", repo.default_branch);
        git(dir, &["rev-list", "--left-right", "--count", &range]).await.map(|s| parse_left_right(&s)).unwrap_or((0, 0))
    };
    let dirty = git(dir, &["status", "--porcelain"]).await.map(|s| !s.trim().is_empty()).unwrap_or(false);
    WorktreeInfo {
        repo_id: repo.id,
        repo_name: repo.name.clone(),
        path: e.path.clone(),
        branch: e.branch.clone(),
        head: e.head.as_ref().map(|h| h.chars().take(8).collect()),
        is_main,
        ahead,
        behind,
        dirty,
        thread_id: None,
        thread_title: None,
    }
}

pub async fn list_for_repo(repo: &Repo) -> AppResult<Vec<WorktreeInfo>> {
    let raw = git(repos::repo_dir(repo), &["worktree", "list", "--porcelain"]).await?;
    let entries = parse_worktree_list(&raw);
    let main_path = std::fs::canonicalize(&repo.path).unwrap_or_else(|_| PathBuf::from(&repo.path));
    let mut out = Vec::new();
    for e in &entries {
        let is_main = std::fs::canonicalize(&e.path).map(|p| p == main_path).unwrap_or(false);
        out.push(describe(repo, e, is_main).await);
    }
    Ok(out)
}

#[tauri::command]
#[specta::specta]
pub async fn agents_worktrees_list(state: State<'_, AppState>) -> AppResult<Vec<WorktreeInfo>> {
    let repos = state.db.call(|c| repos::list_sync(c)).await?;
    let mut all = Vec::new();
    for repo in repos.iter().filter(|r| r.enabled) {
        match list_for_repo(repo).await {
            Ok(v) => all.extend(v),
            Err(e) => log::warn!("worktree list for {} failed: {e}", repo.name),
        }
    }
    let paths: Vec<String> = all.iter().map(|w| w.path.clone()).collect();
    let links = state
        .db
        .call(move |c| {
            let mut out = Vec::new();
            for p in paths {
                let row: Option<(String, String)> = c
                    .query_row(
                        "SELECT id, title FROM agents_threads WHERE worktree_path = ?1 AND archived = 0 AND side_of_thread_id IS NULL ORDER BY updated_at DESC LIMIT 1",
                        [&p],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?;
                out.push(row);
            }
            Ok(out)
        })
        .await?;
    Ok(all
        .into_iter()
        .zip(links)
        .map(|(w, link)| WorktreeInfo { thread_id: link.as_ref().map(|l| l.0.clone()), thread_title: link.map(|l| l.1), ..w })
        .collect())
}

/// Remove a worktree. Refuses when it is dirty or has commits not on the base
/// branch unless `force` is set. Never removes the main checkout.
pub async fn remove(repo: &Repo, path: &str, force: bool) -> AppResult<()> {
    let main = std::fs::canonicalize(&repo.path).ok();
    let target = std::fs::canonicalize(path).ok();
    if target.is_none() || target == main {
        return Err(AppError::invalid("that path is the main checkout or does not exist"));
    }
    let home_wt = dirs::home_dir().map(|h| h.join("worktrees"));
    if !home_wt.as_ref().map(|h| Path::new(path).starts_with(h)).unwrap_or(false) {
        return Err(AppError::invalid("Dossier only removes worktrees under ~/worktrees"));
    }
    let dir = Path::new(path);
    if !force {
        let dirty = git(dir, &["status", "--porcelain"]).await.map(|s| !s.trim().is_empty()).unwrap_or(false);
        if dirty {
            return Err(AppError::Conflict("the worktree has uncommitted changes".into()));
        }
        let range = format!("{}...HEAD", repo.default_branch);
        let (_, ahead) = git(dir, &["rev-list", "--left-right", "--count", &range]).await.map(|s| parse_left_right(&s)).unwrap_or((0, 0));
        if ahead > 0 {
            return Err(AppError::Conflict(format!("the branch has {ahead} commit(s) not on {}", repo.default_branch)));
        }
    }
    let mut args = vec!["worktree", "remove"];
    if force {
        args.push("--force");
    }
    args.push(path);
    git(repos::repo_dir(repo), &args).await?;
    git(repos::repo_dir(repo), &["worktree", "prune"]).await.ok();
    Ok(())
}

/// Remove a worktree only as git allows without `--force` (it refuses on
/// uncommitted or untracked files; ignored build output goes), then prune.
/// The worktree cleanup calls this after its own checks.
pub async fn remove_clean(repo_dir: &Path, path: &str) -> AppResult<()> {
    git(repo_dir, &["worktree", "remove", path]).await?;
    git(repo_dir, &["worktree", "prune"]).await.ok();
    Ok(())
}

/// Check out `branch` again at `path` after its worktree was removed (the
/// branch outlives the worktree). Refuses when the branch is gone.
pub async fn restore_at(repo_dir: &Path, path: &str, branch: &str) -> AppResult<()> {
    if branch.is_empty() || branch == "HEAD" {
        return Err(AppError::invalid("the thread's worktree was removed and it had no branch to restore"));
    }
    let refname = format!("refs/heads/{branch}");
    if git(repo_dir, &["rev-parse", "--verify", "--quiet", &refname]).await.is_err() {
        return Err(AppError::invalid(format!("the thread's worktree was removed and its branch {branch} is gone; start a new thread")));
    }
    git(repo_dir, &["worktree", "prune"]).await.ok();
    git(repo_dir, &["worktree", "add", path, branch]).await?;
    Ok(())
}

/// `restore_at` for a thread's worktree under `~/worktrees`, then the repo's
/// setup script, as for a new worktree.
pub async fn restore(repo: &Repo, path: &str, branch: &str) -> AppResult<()> {
    let p = Path::new(path);
    let home_wt = dirs::home_dir().map(|h| h.join("worktrees"));
    if p.exists() || !home_wt.as_ref().map(|h| p.starts_with(h)).unwrap_or(false) {
        return Err(AppError::invalid("Dossier only restores missing worktrees under ~/worktrees"));
    }
    restore_at(repos::repo_dir(repo), path, branch).await?;
    run_setup(repo, p).await;
    log::info!("agents: restored the worktree {path} on {branch}");
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn agents_worktree_remove(state: State<'_, AppState>, repo_id: i64, path: String, force: Option<bool>) -> AppResult<()> {
    let wt = path.clone();
    let (repo, live) = state
        .db
        .call(move |c| {
            let path = wt;
            let repo = super::store::get_repo(c, repo_id)?;
            let live = super::queries::active_runs(c, super::queries::Scope::Worktree(&path))?;
            Ok((repo, live))
        })
        .await?;
    if live > 0 {
        return Err(AppError::Conflict("an agent is still running in that worktree".into()));
    }
    remove(&repo, &path, force.unwrap_or(false)).await?;
    super::checkpoints::forget_worktree(&state.db, repos::repo_dir(&repo), &path).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_and_paths() {
        assert_eq!(slugify("Fix the login bug!"), "fix-the-login-bug");
        assert_eq!(slugify("  ---  "), "task");
        assert_eq!(slugify("Ünïcode Title"), "n-code-title");
        assert!(slugify("a very long title that keeps going and going and going forever").len() <= 32);
        assert_eq!(unique_slug("Add tests", "a1b2"), "add-tests-a1b2");
        assert_eq!(branch_name("add-tests-a1b2"), "dossier/add-tests-a1b2");
        let p = worktree_path("habits", "add-tests-a1b2");
        assert!(p.ends_with("worktrees/habits-add-tests-a1b2"));
    }

    #[tokio::test]
    async fn a_removed_worktree_is_restored_on_its_branch() {
        use crate::modules::agents::checkpoints::tests::TempRepo;
        let repo = TempRepo::new("restore", true);
        let wt = std::env::temp_dir().join(format!("dossier-restore-wt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&wt);
        let wt_s = wt.to_string_lossy().to_string();
        repo.git(&["worktree", "add", "-q", "--no-track", "-b", "dossier/x", &wt_s, "main"]);
        std::fs::write(wt.join("b.txt"), "work\n").unwrap();
        let in_wt = |args: &[&str]| {
            let out = std::process::Command::new("git").args(args).current_dir(&wt).output().unwrap();
            assert!(out.status.success(), "git {args:?}");
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        in_wt(&["add", "b.txt"]);
        in_wt(&["-c", "user.name=T", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", "commit", "-q", "-m", "work"]);
        let tip = in_wt(&["rev-parse", "HEAD"]);

        remove_clean(repo.path(), &wt_s).await.unwrap();
        assert!(!wt.exists());
        restore_at(repo.path(), &wt_s, "dossier/x").await.unwrap();
        assert_eq!(in_wt(&["symbolic-ref", "--short", "HEAD"]), "dossier/x");
        assert_eq!(in_wt(&["rev-parse", "HEAD"]), tip, "the branch's commits come back");
        assert!(wt.join("b.txt").exists());

        remove_clean(repo.path(), &wt_s).await.unwrap();
        assert!(matches!(restore_at(repo.path(), &wt_s, "dossier/gone").await, Err(AppError::Invalid(_))));
        assert!(matches!(restore_at(repo.path(), &wt_s, "HEAD").await, Err(AppError::Invalid(_))));
        assert!(!wt.exists());
    }

    #[test]
    fn porcelain_list() {
        let v = parse_worktree_list(
            "worktree /Users/x/habits\nHEAD abcdef1234567890\nbranch refs/heads/main\n\nworktree /Users/x/worktrees/habits-fix\nHEAD 1234567890abcdef\nbranch refs/heads/dossier/fix\n\n",
        );
        assert_eq!(v.len(), 2);
        assert_eq!(v[1].branch.as_deref(), Some("dossier/fix"));
        assert_eq!(parse_left_right("3\t5"), (3, 5));
    }
}
