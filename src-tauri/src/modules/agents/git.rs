//! Thin git helpers plus pure parsers for numstat, log and porcelain output.

use std::path::Path;
use std::time::Duration;

use crate::core::error::AppResult;

use super::model::{CommitEntry, NumstatEntry, Summary};

pub const GIT_TIMEOUT: Duration = Duration::from_secs(60);

/// Run `git -C <dir> <args>` and return trimmed stdout. Non-zero exit is an error
/// carrying the stderr tail so the UI can show it.
pub async fn git(dir: &Path, args: &[&str]) -> AppResult<String> {
    crate::core::proc::run("git", dir, args, GIT_TIMEOUT).await
}

pub async fn is_git_repo(dir: &Path) -> bool {
    git(dir, &["rev-parse", "--is-inside-work-tree"]).await.map(|s| s == "true").unwrap_or(false)
}

/// `origin` URL as `owner/name` when it points at GitHub, otherwise the raw URL.
pub fn remote_slug(url: &str) -> Option<String> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    let stripped = url
        .strip_prefix("git@github.com:")
        .or_else(|| url.strip_prefix("https://github.com/"))
        .or_else(|| url.strip_prefix("ssh://git@github.com/"))
        .map(|s| s.trim_end_matches('/').trim_end_matches(".git").to_string());
    Some(stripped.unwrap_or_else(|| url.to_string()))
}

pub async fn read_remote(dir: &Path) -> Option<String> {
    git(dir, &["remote", "get-url", "origin"]).await.ok().and_then(|u| remote_slug(&u))
}

pub async fn read_default_branch(dir: &Path) -> String {
    if let Ok(r) = git(dir, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]).await {
        if let Some(b) = r.strip_prefix("origin/") {
            return b.to_string();
        }
    }
    for cand in ["main", "master"] {
        if git(dir, &["rev-parse", "--verify", "--quiet", cand]).await.is_ok() {
            return cand.to_string();
        }
    }
    "main".to_string()
}

/// `git diff --numstat` lines → entries; `-` for binary files becomes None.
pub fn parse_numstat(s: &str) -> Vec<NumstatEntry> {
    s.lines()
        .filter_map(|l| {
            let mut it = l.splitn(3, '\t');
            let ins = it.next()?.trim();
            let del = it.next()?.trim();
            let path = it.next()?.trim();
            if path.is_empty() {
                return None;
            }
            Some(NumstatEntry {
                path: path.to_string(),
                insertions: ins.parse().ok(),
                deletions: del.parse().ok(),
            })
        })
        .collect()
}

/// `git log --oneline` lines → (sha, subject).
pub fn parse_oneline(s: &str) -> Vec<CommitEntry> {
    s.lines()
        .filter_map(|l| {
            let (sha, subject) = l.trim().split_once(' ')?;
            Some(CommitEntry { sha: sha.to_string(), subject: subject.to_string() })
        })
        .collect()
}

/// `git status --porcelain` → paths (rename shows the new path).
pub fn parse_porcelain(s: &str) -> Vec<String> {
    s.lines()
        .filter(|l| l.len() > 3)
        .map(|l| {
            let p = &l[3..];
            p.rsplit(" -> ").next().unwrap_or(p).to_string()
        })
        .collect()
}

/// Parse the swap line from `sysctl -n vm.swapusage`. Returns (total_mb, free_mb).
pub fn parse_swapusage(s: &str) -> Option<(f64, f64)> {
    fn grab(s: &str, key: &str) -> Option<f64> {
        let idx = s.find(key)?;
        let rest = s[idx + key.len()..].trim_start_matches(|c| c == ' ' || c == '=');
        let num: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        num.parse().ok()
    }
    Some((grab(s, "total")?, grab(s, "free")?))
}

/// Summarise the work on a worktree branch relative to its base.
pub async fn summarise(dir: &Path, base: &str, run_id: i64) -> Summary {
    let range = format!("{base}...HEAD");
    let numstat = git(dir, &["diff", "--numstat", &range]).await.unwrap_or_default();
    let stat = git(dir, &["diff", "--stat=100", &range]).await.unwrap_or_default();
    let log = git(dir, &["log", "--oneline", "--no-decorate", &format!("{base}..HEAD")])
        .await
        .unwrap_or_default();
    let status = git(dir, &["status", "--porcelain"]).await.unwrap_or_default();
    let entries = parse_numstat(&numstat);
    let insertions = entries.iter().filter_map(|e| e.insertions).sum();
    let deletions = entries.iter().filter_map(|e| e.deletions).sum();
    Summary {
        run_id,
        files_changed: entries.len() as i64,
        insertions,
        deletions,
        numstat: entries,
        commits: parse_oneline(&log),
        uncommitted: parse_porcelain(&status),
        diff_stat: stat,
        blocked: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numstat_parses_binary_and_text() {
        let v = parse_numstat("3\t1\tsrc/a.rs\n-\t-\timg.png\n\n");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].path, "src/a.rs");
        assert_eq!(v[0].insertions, Some(3));
        assert_eq!(v[1].insertions, None);
    }

    #[test]
    fn oneline_and_porcelain() {
        let c = parse_oneline("abc123 feat: thing\ndef456 fix: other");
        assert_eq!(c[1].subject, "fix: other");
        let p = parse_porcelain(" M src/a.rs\n?? new.txt\nR  old.rs -> new.rs");
        assert_eq!(p, vec!["src/a.rs", "new.txt", "new.rs"]);
    }

    #[test]
    fn swapusage_line() {
        let (t, f) = parse_swapusage("total = 2048.00M  used = 1234.00M  free = 814.00M  (encrypted)").unwrap();
        assert_eq!(t, 2048.0);
        assert_eq!(f, 814.0);
        assert!(parse_swapusage("garbage").is_none());
    }

    #[test]
    fn remote_slugs() {
        assert_eq!(remote_slug("git@github.com:octo-dev/habits.git").unwrap(), "octo-dev/habits");
        assert_eq!(remote_slug("https://github.com/acme-labs/notes-app").unwrap(), "acme-labs/notes-app");
        assert!(remote_slug("  ").is_none());
    }
}
