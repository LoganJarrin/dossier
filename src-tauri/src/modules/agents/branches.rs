//! The new-thread composer's base-branch picker: the repo's local and
//! remote branches (`git for-each-ref`), and checking the branch the owner
//! picked before a worktree is made from it.

use serde::Serialize;
use tauri::State;

use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

use super::git::git;
use super::model::Repo;
use super::repos;

/// The most branches listed (newest commits first).
pub const MAX_BRANCHES: usize = 500;
const MAX_REF_LEN: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BranchRef {
    /// `main`, `feature/x` or, for a remote branch, `origin/main`.
    pub name: String,
    pub remote: bool,
    /// The repo's default branch (local or on origin).
    pub is_default: bool,
    /// Committer date of its tip (ISO 8601).
    pub committed_at: Option<String>,
}

impl BranchRef {
    /// The full ref given to git, so a local branch named like a remote one is never mistaken for it.
    pub fn full_ref(&self) -> String {
        if self.remote { format!("refs/remotes/{}", self.name) } else { format!("refs/heads/{}", self.name) }
    }
}

/// A branch name as the composer sends it, checked against git's ref rules
/// (`git check-ref-format`) and kept from looking like an option.
pub fn check_ref_name(name: &str) -> AppResult<&str> {
    let n = name.trim();
    let bad = |why: &str| Err(AppError::invalid(format!("“{n}” is not a branch name: {why}")));
    if n.is_empty() {
        return Err(AppError::invalid("pick a base branch"));
    }
    if n.len() > MAX_REF_LEN {
        return bad("it is too long");
    }
    if n.starts_with('-') {
        return bad("it starts with '-'");
    }
    if n == "@" || n == "HEAD" || n.starts_with('/') || n.ends_with('/') || n.ends_with('.') || n.ends_with(".lock") {
        return bad("git doesn't allow that form");
    }
    if n.contains("..") || n.contains("@{") || n.contains("//") || n.split('/').any(|part| part.starts_with('.')) {
        return bad("git doesn't allow '..', '@{', '//' or a part starting with '.'");
    }
    if n.chars().any(|c| c.is_control() || c.is_whitespace() || matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\')) {
        return bad("it contains a space or one of ~ ^ : ? * [ \\");
    }
    Ok(n)
}

/// `git for-each-ref --format='%(refname)%09%(committerdate:iso-strict)'`
/// output → branches: symbolic `*/HEAD` refs dropped, the default branch
/// (local, then on origin) first, the rest in the order git gave them.
pub fn parse_refs(out: &str, default_branch: &str) -> Vec<BranchRef> {
    let origin_default = format!("origin/{default_branch}");
    let mut v: Vec<BranchRef> = out
        .lines()
        .filter_map(|line| {
            let (refname, date) = line.split_once('\t').unwrap_or((line, ""));
            let (name, remote) = if let Some(n) = refname.strip_prefix("refs/heads/") {
                (n, false)
            } else if let Some(n) = refname.strip_prefix("refs/remotes/") {
                (n, true)
            } else {
                return None;
            };
            if name.is_empty() || (remote && (name.ends_with("/HEAD") || !name.contains('/'))) {
                return None;
            }
            let is_default = if remote { name == origin_default } else { name == default_branch };
            let date = date.trim();
            Some(BranchRef { name: name.to_string(), remote, is_default, committed_at: (!date.is_empty()).then(|| date.to_string()) })
        })
        .take(MAX_BRANCHES)
        .collect();
    v.sort_by_key(|b| match (b.is_default, b.remote) {
        (true, false) => 0,
        (true, true) => 1,
        _ => 2,
    });
    v
}

/// The repo's branches, newest commits first, default branch on top.
pub async fn list(repo: &Repo) -> AppResult<Vec<BranchRef>> {
    let out = git(
        repos::repo_dir(repo),
        &["for-each-ref", "--sort=-committerdate", "--format=%(refname)%09%(committerdate:iso-strict)", "refs/heads", "refs/remotes"],
    )
    .await?;
    Ok(parse_refs(&out, &repo.default_branch))
}

/// The branch the owner picked, if it is one of the repo's branches and
/// points at a commit.
pub async fn resolve(repo: &Repo, name: &str) -> AppResult<BranchRef> {
    let name = check_ref_name(name)?;
    let found = list(repo).await?.into_iter().find(|b| b.name == name).ok_or_else(|| AppError::invalid(format!("{name} is not a branch of {}", repo.name)))?;
    let commit = format!("{}^{{commit}}", found.full_ref());
    git(repos::repo_dir(repo), &["rev-parse", "--verify", "--quiet", &commit]).await.map_err(|_| AppError::invalid(format!("{name} does not point at a commit")))?;
    Ok(found)
}

#[tauri::command]
#[specta::specta]
pub async fn agents_repo_branches(state: State<'_, AppState>, repo_id: i64) -> AppResult<Vec<BranchRef>> {
    let repo = state.db.call(move |c| super::store::get_repo(c, repo_id)).await?;
    list(&repo).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ref_names_follow_gits_rules_and_never_look_like_options() {
        for ok in ["main", "feature/login-fix", "origin/main", "release-1.2", "dossier/fix-a1b2", "  main  "] {
            assert!(check_ref_name(ok).is_ok(), "{ok}");
        }
        assert_eq!(check_ref_name(" main ").unwrap(), "main");
        for bad in [
            "", " ", "-b", "--upload-pack=x", "a..b", "a b", "a~1", "a^", "a:b", "a?", "a*", "a[0]", "a\\b", "a@{1}", "/main", "main/", "main.", "x.lock",
            "a//b", ".hidden", "a/.b", "HEAD", "@", "tab\there",
        ] {
            assert!(matches!(check_ref_name(bad), Err(AppError::Invalid(_))), "{bad:?}");
        }
        assert!(check_ref_name(&"x".repeat(MAX_REF_LEN + 1)).is_err());
    }

    #[test]
    fn refs_parse_with_the_default_branch_first() {
        let out = "refs/heads/feature\t2026-11-29T10:00:00+00:00\n\
                   refs/remotes/origin/HEAD\t2026-11-28T10:00:00+00:00\n\
                   refs/remotes/origin/main\t2026-11-28T10:00:00+00:00\n\
                   refs/heads/main\t2026-11-27T10:00:00+00:00\n\
                   refs/remotes/origin/feature\t2026-11-26T10:00:00+00:00\n\
                   refs/remotes/origin\t\n\
                   refs/tags/v1\t2026-11-25T10:00:00+00:00\n";
        let v = parse_refs(out, "main");
        let names: Vec<(&str, bool, bool)> = v.iter().map(|b| (b.name.as_str(), b.remote, b.is_default)).collect();
        assert_eq!(names, [("main", false, true), ("origin/main", true, true), ("feature", false, false), ("origin/feature", true, false)]);
        assert_eq!(v[2].committed_at.as_deref(), Some("2026-11-29T10:00:00+00:00"));
        assert_eq!(v[0].full_ref(), "refs/heads/main");
        assert_eq!(v[1].full_ref(), "refs/remotes/origin/main");
        assert!(parse_refs("", "main").is_empty());
    }
}
