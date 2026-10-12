//! `gh` and networked git calls (push), with failures mapped to readable
//! `AppError::External` sentences. Processes run through `core::proc`.

use std::path::Path;
use std::time::Duration;

use crate::core::error::{AppError, AppResult};
use crate::core::proc::exec;
use crate::core::text::tail;

pub const GH_TIMEOUT: Duration = Duration::from_secs(45);
pub const PUSH_TIMEOUT: Duration = Duration::from_secs(120);
pub const MERGE_TIMEOUT: Duration = Duration::from_secs(90);
pub const LOG_TIMEOUT: Duration = Duration::from_secs(90);

/// First two arguments, for error messages (`pr create`, `push -u`).
fn label(args: &[String]) -> String {
    args.iter().take(2).cloned().collect::<Vec<_>>().join(" ")
}

/// `gh args…`; stdout on success, a readable sentence on failure.
pub async fn gh(dir: &Path, args: &[String], timeout: Duration) -> AppResult<String> {
    let out = exec("gh", dir, args, timeout).await?;
    if out.ok() {
        Ok(out.stdout)
    } else {
        Err(AppError::External(describe_gh_error(&label(args), &out.stderr)))
    }
}

/// `git push -u origin <branch>` from a thread's worktree: a `dossier/…`
/// branch, or a "Work on PR" thread's adopted PR branch. Callers check the
/// branch against the default branch with [`check_thread_branch`].
pub async fn push_branch_for(dir: &Path, branch: &str, adopted: Option<&str>) -> AppResult<()> {
    if adopted == Some(branch) {
        check_ref_name(branch)?;
    } else {
        check_branch(branch)?;
    }
    push(dir, branch).await
}

async fn push(dir: &Path, branch: &str) -> AppResult<()> {
    let args: Vec<String> = ["push", "-u", "origin", branch].iter().map(|s| s.to_string()).collect();
    let out = exec("git", dir, &args, PUSH_TIMEOUT).await?;
    if out.ok() {
        Ok(())
    } else {
        Err(AppError::External(describe_push_error(&out.stderr)))
    }
}

/// Map gh's stderr to a sentence the owner can act on.
pub fn describe_gh_error(what: &str, stderr: &str) -> String {
    let s = stderr.trim();
    let lower = s.to_lowercase();
    if lower.contains("gh auth login") || lower.contains("not logged in") || lower.contains("authentication required") {
        return "gh is not signed in to GitHub. Run `gh auth login` in a terminal, then try again.".into();
    }
    if lower.contains("could not resolve host") || lower.contains("connection refused") || lower.contains("i/o timeout") {
        return "GitHub could not be reached. Check the network connection and try again.".into();
    }
    if lower.contains("http 403") || lower.contains("resource not accessible") {
        return "GitHub refused the request (403). The gh token may not have access to this repository.".into();
    }
    if lower.contains("http 404") || lower.contains("could not resolve to a repository") {
        return "GitHub could not find that repository or pull request. Check the repository's remote in Settings.".into();
    }
    if s.is_empty() {
        return format!("gh {what} failed without an error message.");
    }
    format!("gh {what} failed: {}", tail(s, 400))
}

/// Map `git push` stderr to a sentence the owner can act on.
pub fn describe_push_error(stderr: &str) -> String {
    let s = stderr.trim();
    let lower = s.to_lowercase();
    if lower.contains("could not read username")
        || lower.contains("authentication failed")
        || lower.contains("permission denied")
        || lower.contains("terminal prompts disabled")
    {
        return "git could not authenticate with the remote. Make sure `git push` works for this repository in a terminal (for example run `gh auth setup-git`), then try again.".into();
    }
    if lower.contains("non-fast-forward") || lower.contains("[rejected]") || lower.contains("fetch first") {
        return "The remote branch has commits this worktree does not have. Ask the agent to pull and rebase, then try again.".into();
    }
    if lower.contains("could not resolve host") {
        return "The git remote could not be reached. Check the network connection and try again.".into();
    }
    if s.is_empty() {
        return "git push failed without an error message.".into();
    }
    format!("git push failed: {}", tail(s, 400))
}

fn slug_part_ok(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 100
        && !p.starts_with('-')
        && !p.starts_with('.')
        && p.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// `owner/name` when the repo's remote is a GitHub slug, else None.
pub fn repo_slug(remote: Option<&str>) -> Option<String> {
    let r = remote?.trim();
    let (owner, name) = r.split_once('/')?;
    if slug_part_ok(owner) && slug_part_ok(name) { Some(r.to_string()) } else { None }
}

/// Like `repo_slug` but an error with a sentence when the remote is unusable.
pub fn require_slug(remote: Option<&str>) -> AppResult<String> {
    repo_slug(remote).ok_or_else(|| {
        AppError::invalid("this repository has no GitHub remote; set it as owner/name in Settings → Repositories & agents")
    })
}

/// Branches Dossier pushes, opens and merges are its own `dossier/<slug>` ones.
pub fn check_branch(b: &str) -> AppResult<()> {
    let ok = b.starts_with("dossier/")
        && b.len() > "dossier/".len()
        && b.len() <= 120
        && !b.contains("..")
        && !b.contains("//")
        && !b.ends_with('/')
        && !b.ends_with(".lock")
        && b.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'));
    if ok { Ok(()) } else { Err(AppError::invalid(format!("Dossier only opens pull requests for its own dossier/… branches, not {b}"))) }
}

/// A branch name safe to pass to git and gh (it comes from GitHub when a
/// thread adopts an existing PR): no option-like or relative parts.
pub fn check_ref_name(b: &str) -> AppResult<()> {
    let ok = !b.is_empty()
        && b.len() <= 200
        && !b.starts_with('-')
        && !b.starts_with('/')
        && !b.starts_with('.')
        && !b.contains("..")
        && !b.contains("//")
        && !b.contains("/.")
        && !b.ends_with('/')
        && !b.ends_with(".lock")
        && b != "HEAD"
        && b.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'));
    if ok { Ok(()) } else { Err(AppError::invalid(format!("{b} is not a branch name Dossier will use"))) }
}

/// The branch Dossier may push, open and merge for a thread: its own
/// `dossier/…` branch, or the existing PR branch a "Work on PR" thread
/// adopted, never the default branch.
pub fn check_thread_branch(branch: &str, adopted: Option<&str>, default_branch: &str) -> AppResult<()> {
    if branch == default_branch {
        return Err(AppError::invalid("Dossier never pushes the default branch"));
    }
    if adopted == Some(branch) { check_ref_name(branch) } else { check_branch(branch) }
}

/// Thread ids are UUIDs; reject anything else before touching the database.
pub fn check_thread_id(id: &str) -> AppResult<()> {
    let ok = !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if ok { Ok(()) } else { Err(AppError::invalid("that is not a thread id")) }
}

pub fn argv(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| s.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gh_errors_are_sentences() {
        let m = describe_gh_error("pr create", "To get started with GitHub CLI, please run:  gh auth login");
        assert!(m.contains("not signed in"));
        assert!(describe_gh_error("pr view", "HTTP 403: Resource not accessible by integration").contains("403"));
        assert!(describe_gh_error("pr view", "").contains("without an error"));
        assert!(describe_gh_error("pr merge", "Pull request is not mergeable").starts_with("gh pr merge failed:"));
    }

    #[test]
    fn push_errors_are_sentences() {
        assert!(describe_push_error("fatal: could not read Username for 'https://github.com'").contains("authenticate"));
        assert!(describe_push_error(" ! [rejected] dossier/x -> dossier/x (non-fast-forward)").contains("pull and rebase"));
        assert!(describe_push_error("weird").starts_with("git push failed:"));
    }

    #[test]
    fn slugs_and_branches() {
        assert_eq!(repo_slug(Some("octo-dev/habits")).as_deref(), Some("octo-dev/habits"));
        assert!(repo_slug(Some("https://gitlab.com/x/y")).is_none());
        assert!(repo_slug(Some("a/b/c")).is_none());
        assert!(repo_slug(Some("-x/y")).is_none());
        assert!(repo_slug(None).is_none());
        assert!(require_slug(Some("")).is_err());
        assert!(check_branch("dossier/fix-login-a1b2").is_ok());
        assert!(check_branch("main").is_err());
        assert!(check_branch("dossier/").is_err());
        assert!(check_branch("dossier/../main").is_err());
        assert!(check_branch("dossier/x y").is_err());
        assert!(check_thread_id("0f8c2c1e-1111-4a4a-9b9b-123456789abc").is_ok());
        assert!(check_ref_name("feature/login-fix").is_ok());
        for bad in ["", "-f", "a..b", "a b", "/x", "x/", "x.lock", "a/.b", "HEAD", "a;b"] {
            assert!(check_ref_name(bad).is_err(), "{bad}");
        }
        assert!(check_thread_branch("dossier/x", None, "main").is_ok());
        assert!(check_thread_branch("feature/login", None, "main").is_err(), "only an adopted branch may leave dossier/");
        assert!(check_thread_branch("feature/login", Some("feature/login"), "main").is_ok());
        assert!(check_thread_branch("feature/other", Some("feature/login"), "main").is_err());
        assert!(check_thread_branch("main", Some("main"), "main").is_err(), "never the default branch");
        assert!(check_thread_id("x; rm -rf").is_err());
    }
}
