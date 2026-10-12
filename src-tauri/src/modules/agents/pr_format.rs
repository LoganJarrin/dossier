//! Pure helpers for the merge loop: PR title and body, the PR URL gh prints,
//! and merge flags.

use std::fmt;
use std::str::FromStr;

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use serde::{Deserialize, Serialize};

use crate::core::error::{AppError, AppResult};

use super::model::CommitEntry;

const MAX_TITLE: usize = 200;
const MAX_ANSWER: usize = 20_000;
const MAX_STAT: usize = 8_000;
const MAX_COMMITS: usize = 50;
const MAX_NOTES: usize = 8;

/// Merge strategies a repo may choose, as stored in
/// `agents_repo_settings.merge_method`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum MergeMethod {
    /// What a repo uses until its settings say otherwise.
    #[default]
    Squash,
    Merge,
    Rebase,
}

impl MergeMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            MergeMethod::Squash => "squash",
            MergeMethod::Merge => "merge",
            MergeMethod::Rebase => "rebase",
        }
    }

    /// The `gh pr merge` flag.
    pub fn flag(self) -> &'static str {
        match self {
            MergeMethod::Squash => "--squash",
            MergeMethod::Merge => "--merge",
            MergeMethod::Rebase => "--rebase",
        }
    }
}

impl fmt::Display for MergeMethod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for MergeMethod {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        Ok(match s {
            "squash" => MergeMethod::Squash,
            "merge" => MergeMethod::Merge,
            "rebase" => MergeMethod::Rebase,
            _ => return Err(()),
        })
    }
}

impl FromSql for MergeMethod {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        v.as_str()?.parse().map_err(|()| FromSqlError::InvalidType)
    }
}

impl ToSql for MergeMethod {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(self.as_str()))
    }
}

/// One-line PR title from the thread title.
pub fn pr_title(thread_title: &str) -> AppResult<String> {
    let one_line = thread_title.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = one_line.trim_end_matches('…').trim();
    if t.is_empty() {
        return Err(AppError::invalid("give the thread a title before opening a pull request"));
    }
    Ok(t.chars().take(MAX_TITLE).collect())
}

/// Lines of the final answer that talk about tests or verification.
pub fn test_notes(answer: &str) -> Vec<String> {
    const WORDS: &[&str] = &["test", "verif", "build", "lint", "type-check", "typecheck", "tsc", "cargo"];
    answer
        .lines()
        .map(|l| l.trim().trim_start_matches(|c: char| c == '-' || c == '*' || c == '•').trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter(|l| {
            let lower = l.to_lowercase();
            WORDS.iter().any(|w| lower.contains(w))
        })
        .take(MAX_NOTES)
        .map(|l| crate::core::text::truncate_chars(l, 300))
        .collect()
}

/// Inputs for the PR body, all taken from the run summary.
pub struct PrBodyInput<'a> {
    pub final_answer: Option<&'a str>,
    pub diff_stat: &'a str,
    pub commits: &'a [CommitEntry],
    pub files_changed: i64,
    pub insertions: i64,
    pub deletions: i64,
}

/// Markdown body: summary, diffstat, commits, test notes.
pub fn pr_body(i: &PrBodyInput) -> String {
    let answer = i.final_answer.map(str::trim).filter(|a| !a.is_empty());
    let mut out = String::from("## Summary\n\n");
    out.push_str(&answer.map(|a| crate::core::text::truncate_chars(a, MAX_ANSWER)).unwrap_or_else(|| "The agent finished without a final summary.".into()));
    out.push_str(&format!(
        "\n\n## Changes\n\n{} files changed, +{} −{}\n",
        i.files_changed, i.insertions, i.deletions
    ));
    if !i.diff_stat.trim().is_empty() {
        out.push_str(&format!("\n```\n{}\n```\n", crate::core::text::truncate_chars(i.diff_stat.trim_end(), MAX_STAT)));
    }
    out.push_str("\n## Commits\n\n");
    for c in i.commits.iter().take(MAX_COMMITS) {
        out.push_str(&format!("- `{}` {}\n", c.sha, c.subject));
    }
    if i.commits.len() > MAX_COMMITS {
        out.push_str(&format!("- …and {} more\n", i.commits.len() - MAX_COMMITS));
    }
    out.push_str("\n## Test notes\n\n");
    let notes = answer.map(test_notes).unwrap_or_default();
    if notes.is_empty() {
        out.push_str("The agent did not report running tests. Verify before merging.\n");
    } else {
        for n in notes {
            out.push_str(&format!("- {n}\n"));
        }
    }
    out
}

/// Find `https://github.com/<o>/<r>/pull/<n>` in gh output → (number, url).
pub fn parse_pr_url(s: &str) -> Option<(i64, String)> {
    s.split_whitespace().rev().find_map(|tok| {
        let tok = tok.trim_matches(|c: char| c == '"' || c == '\'' || c == '<' || c == '>' || c == ',');
        if !tok.starts_with("https://") {
            return None;
        }
        let (_, rest) = tok.rsplit_once("/pull/")?;
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        let n: i64 = digits.parse().ok()?;
        let end = tok.find("/pull/")? + "/pull/".len() + digits.len();
        Some((n, tok[..end].to_string()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commits() -> Vec<CommitEntry> {
        vec![CommitEntry { sha: "abc1234".into(), subject: "feat: add x".into() }]
    }

    #[test]
    fn title_is_one_line_and_required() {
        assert_eq!(pr_title("Fix   login\nbug…").unwrap(), "Fix login bug");
        assert!(pr_title("  \n ").is_err());
        assert_eq!(pr_title(&"x".repeat(500)).unwrap().len(), 200);
    }

    #[test]
    fn body_has_sections_and_footer() {
        let c = commits();
        let b = pr_body(&PrBodyInput {
            final_answer: Some("Added x.\n- Ran cargo test: 12 passed\n- Unrelated line"),
            diff_stat: " src/x.rs | 3 ++-\n 1 file changed",
            commits: &c,
            files_changed: 1,
            insertions: 2,
            deletions: 1,
        });
        assert!(b.starts_with("## Summary\n\nAdded x."));
        assert!(b.contains("1 files changed, +2 −1"));
        assert!(b.contains("```\n src/x.rs"));
        assert!(b.contains("- `abc1234` feat: add x"));
        assert!(b.contains("- Ran cargo test: 12 passed"));
        let notes = b.split("## Test notes").nth(1).unwrap();
        assert!(!notes.contains("Unrelated"));
        assert!(!b.contains("Generated with"));
    }

    #[test]
    fn body_without_answer_or_tests() {
        let b = pr_body(&PrBodyInput { final_answer: None, diff_stat: "", commits: &[], files_changed: 0, insertions: 0, deletions: 0 });
        assert!(b.contains("without a final summary"));
        assert!(b.contains("did not report running tests"));
        assert!(!b.contains("```"));
    }

    #[test]
    fn pr_urls() {
        let out = "Creating pull request for dossier/x into main\n\nhttps://github.com/octo-dev/habits/pull/42\n";
        assert_eq!(parse_pr_url(out), Some((42, "https://github.com/octo-dev/habits/pull/42".into())));
        let exists = "a pull request for branch \"dossier/x\" into branch \"main\" already exists:\nhttps://github.com/o/r/pull/7";
        assert_eq!(parse_pr_url(exists).map(|p| p.0), Some(7));
        assert!(parse_pr_url("no url here").is_none());
    }

    #[test]
    fn merge_methods_keep_their_wire_strings_and_flags() {
        let all = [MergeMethod::Squash, MergeMethod::Merge, MergeMethod::Rebase];
        let wire = ["squash", "merge", "rebase"];
        assert_eq!(serde_json::to_value(all).unwrap(), serde_json::json!(wire));
        for (method, s) in all.into_iter().zip(wire) {
            assert_eq!(method.as_str(), s);
            assert_eq!(s.parse::<MergeMethod>(), Ok(method));
            assert_eq!(method.flag(), format!("--{s}"));
        }
        assert!("yolo".parse::<MergeMethod>().is_err());
        assert!(serde_json::from_str::<MergeMethod>("\"yolo\"").is_err());
        assert_eq!(MergeMethod::default(), MergeMethod::Squash);
    }
}
