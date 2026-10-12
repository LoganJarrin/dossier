//! Pure formatting for handoff notes: the stored entry shape, its Markdown in
//! the style of the owner's `masterinfo.md` logs, the system-prompt rule that
//! asks the agent to append its own entry, and path validation.

use std::path::Path;

use serde::Serialize;

use crate::core::error::{AppError, AppResult};

use super::model::{CommitEntry, NumstatEntry};

const MAX_PROMPT_LINES: usize = 6;
const MAX_PROMPT: usize = 600;
const MAX_SUMMARY: usize = 4_000;
const MAX_FILES: usize = 30;
const MAX_PATH: usize = 200;

/// One finished run, snapshotted so history survives archiving and merging.
#[derive(Debug, Clone, Serialize, Default, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Handoff {
    pub id: i64,
    pub run_id: i64,
    pub thread_id: String,
    pub repo_id: i64,
    pub day: String,
    pub thread_title: String,
    pub model: String,
    pub state: super::state::RunState,
    pub prompt: String,
    pub summary: String,
    pub files: Vec<NumstatEntry>,
    pub commits: Vec<CommitEntry>,
    pub insertions: i64,
    pub deletions: i64,
    pub pr_number: Option<i64>,
    pub pr_url: Option<String>,
    pub ended_at: String,
    pub markdown: String,
}

pub fn model_label(model: &str) -> String {
    match model {
        "fable" => "Fable 5.1".into(),
        "opus" => "Opus 5.5".into(),
        "sonnet" => "Sonnet 5.5".into(),
        other => other.to_string(),
    }
}

/// `## YYYY-MM-DD · PR #N · title`, the heading shape of masterinfo.md.
pub fn heading(h: &Handoff) -> String {
    let title = h.thread_title.split_whitespace().collect::<Vec<_>>().join(" ");
    match h.pr_number {
        Some(n) => format!("## {} · PR #{n} · {title}", h.day),
        None => format!("## {} · {title}", h.day),
    }
}

fn quote_prompt(prompt: &str) -> String {
    let short = crate::core::text::truncate_chars(prompt.trim(), MAX_PROMPT);
    let lines: Vec<&str> = short.lines().filter(|l| !l.trim().is_empty()).take(MAX_PROMPT_LINES).collect();
    lines.iter().map(|l| format!("> {}", l.trim())).collect::<Vec<_>>().join("\n")
}

fn files_block(h: &Handoff) -> String {
    let mut out = format!("**Files changed** ({}, +{} −{})\n", h.files.len(), h.insertions, h.deletions);
    for f in h.files.iter().take(MAX_FILES) {
        match (f.insertions, f.deletions) {
            (Some(i), Some(d)) => out.push_str(&format!("- `{}` (+{i} −{d})\n", f.path)),
            _ => out.push_str(&format!("- `{}` (binary)\n", f.path)),
        }
    }
    if h.files.len() > MAX_FILES {
        out.push_str(&format!("- …and {} more\n", h.files.len() - MAX_FILES));
    }
    out
}

/// The entry as Markdown, ready to paste into a masterinfo-style log.
pub fn handoff_markdown(h: &Handoff) -> String {
    let mut meta = format!("**Model:** {} · **Run:** {}", model_label(&h.model), h.state);
    if let Some(url) = &h.pr_url {
        meta.push_str(&format!(" · **PR:** {url}"));
    }
    let summary = h.summary.trim();
    let mut out = format!("{}\n{meta}\n\n**Prompt**\n{}\n\n**What shipped**\n", heading(h), quote_prompt(&h.prompt));
    out.push_str(&if summary.is_empty() { "No final summary.".to_string() } else { crate::core::text::truncate_chars(summary, MAX_SUMMARY) });
    out.push_str("\n\n");
    if !h.files.is_empty() {
        out.push_str(&files_block(h));
        out.push('\n');
    }
    if !h.commits.is_empty() {
        out.push_str("**Commits**\n");
        for c in &h.commits {
            out.push_str(&format!("- `{}` {}\n", c.sha, c.subject));
        }
    }
    out.trim_end().to_string() + "\n"
}

/// Line added to the agent's system prompt when the repo appends handoffs.
pub fn handoff_rule(path: &str) -> String {
    format!(
        "Handoff log: before your final commit, add an entry for this task to `{path}` in the repository root and include \
         it in the same commit as your work. Put the new entry at the top of the log, below the file's introduction, and \
         match the existing entries: a `## YYYY-MM-DD · <title>` heading (with `PR #N` when a pull request exists) \
         followed by **What shipped**, **What didn't work / what I tried first** and **Follow-ups**. Keep it brief and factual."
    )
}

/// Validate a repo-relative handoff file path.
pub fn check_handoff_path(p: &str) -> AppResult<String> {
    let p = p.trim();
    if p.is_empty() {
        return Err(AppError::invalid("choose a file for the handoff log, for example masterinfo.md"));
    }
    if p.len() > MAX_PATH {
        return Err(AppError::invalid("the handoff file path is too long"));
    }
    if p.starts_with('/') || p.starts_with('~') || p.starts_with('\\') || p.contains(':') {
        return Err(AppError::invalid("the handoff file must be a path inside the repository, such as masterinfo.md"));
    }
    if p.split(['/', '\\']).any(|seg| seg == ".." || seg.is_empty()) {
        return Err(AppError::invalid("the handoff file path may not contain '..' or empty segments"));
    }
    let ok = p.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | ' '));
    if !ok {
        return Err(AppError::invalid("use letters, digits, spaces, '-', '_', '.' and '/' in the handoff file path"));
    }
    Ok(p.to_string())
}

/// `masterinfo.md` when the repo root has one.
pub fn default_handoff_path(repo_dir: &Path) -> Option<String> {
    repo_dir.join("masterinfo.md").is_file().then(|| "masterinfo.md".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Handoff {
        Handoff {
            day: "2026-10-12".into(),
            thread_title: "Fix  login bug".into(),
            model: "opus".into(),
            state: super::super::state::RunState::Done,
            prompt: "Fix the login bug.\n\nIt fails on Safari.".into(),
            summary: "Fixed the cookie flag.".into(),
            files: vec![
                NumstatEntry { path: "src/a.rs".into(), insertions: Some(3), deletions: Some(1) },
                NumstatEntry { path: "img.png".into(), insertions: None, deletions: None },
            ],
            commits: vec![CommitEntry { sha: "abc1234".into(), subject: "fix: cookie flag".into() }],
            insertions: 3,
            deletions: 1,
            ..Default::default()
        }
    }

    #[test]
    fn markdown_matches_log_shape() {
        let md = handoff_markdown(&sample());
        assert!(md.starts_with("## 2026-10-12 · Fix login bug\n**Model:** Opus 5.5 · **Run:** done\n"));
        assert!(md.contains("> Fix the login bug.\n> It fails on Safari."));
        assert!(md.contains("**What shipped**\nFixed the cookie flag."));
        assert!(md.contains("- `src/a.rs` (+3 −1)"));
        assert!(md.contains("- `img.png` (binary)"));
        assert!(md.contains("- `abc1234` fix: cookie flag"));
        assert!(md.ends_with('\n'));
    }

    #[test]
    fn markdown_with_pr_and_empty_summary() {
        let h = Handoff { pr_number: Some(42), pr_url: Some("https://github.com/o/r/pull/42".into()), summary: " ".into(), files: vec![], commits: vec![], ..sample() };
        let md = handoff_markdown(&h);
        assert!(md.starts_with("## 2026-10-12 · PR #42 · Fix login bug"));
        assert!(md.contains("**PR:** https://github.com/o/r/pull/42"));
        assert!(md.contains("No final summary."));
        assert!(!md.contains("**Files changed**"));
    }

    #[test]
    fn rule_names_the_file() {
        let r = handoff_rule("masterinfo.md");
        assert!(r.contains("`masterinfo.md`"));
        assert!(r.contains("same commit"));
        assert!(r.contains("**Follow-ups**"));
    }

    #[test]
    fn paths_are_repo_relative() {
        assert_eq!(check_handoff_path(" masterinfo.md ").unwrap(), "masterinfo.md");
        assert!(check_handoff_path("docs/HANDOFF.md").is_ok());
        assert!(check_handoff_path("").is_err());
        assert!(check_handoff_path("/etc/passwd").is_err());
        assert!(check_handoff_path("~/x.md").is_err());
        assert!(check_handoff_path("../x.md").is_err());
        assert!(check_handoff_path("a//b.md").is_err());
        assert!(check_handoff_path("x`y.md").is_err());
        assert_eq!(model_label("fable"), "Fable 5.1");
        assert!(default_handoff_path(Path::new("/definitely/not/here")).is_none());
    }
}
