//! The cleanup script (pure). Dossier never deletes anything from a script
//! it runs itself: the owner copies this, reads it and runs it. Tool-native
//! commands come first; plain folders are moved into a dated folder in the
//! Trash so they can be dragged back until the Trash is emptied.

use super::model::{Action, Finding, Recommendation, Tier};
use super::rules::{Cmd, Rule};
use super::tools::{self, PathOverride};

/// Decimal gigabytes like Finder ("13.4 GB").
pub fn format_bytes(n: u64) -> String {
    const K: f64 = 1000.0;
    let b = n as f64;
    if b >= K * K * K {
        format!("{:.1} GB", b / (K * K * K))
    } else if b >= K * K {
        format!("{:.0} MB", b / (K * K))
    } else if b >= K {
        format!("{:.0} KB", b / K)
    } else {
        format!("{n} B")
    }
}

/// Single-quote for bash: `it's` → `'it'\''s'`.
pub fn sq(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

fn rel<'a>(path: &'a str, home: &str) -> Option<&'a str> {
    path.strip_prefix(home).and_then(|r| r.strip_prefix('/')).filter(|r| !r.is_empty())
}

/// A path for the script: `"$HOME"/'Library/Caches/x'` under home, else quoted.
pub fn shell_path(path: &str, home: &str) -> String {
    match rel(path, home) {
        Some(r) => format!("\"$HOME\"/{}", sq(r)),
        None => sq(path),
    }
}

/// A unique, flat name inside the Trash folder: `notes-app/node_modules`
/// becomes `notes-app__node_modules`.
pub fn trash_name(path: &str, home: &str) -> String {
    let r = rel(path, home).unwrap_or(path).trim_start_matches('/');
    r.replace('/', "__")
}

pub fn trash_prelude(stamp: &str) -> [String; 2] {
    [format!("TRASH=\"$HOME/.Trash/Dossier cleanup {stamp}\""), "mkdir -p \"$TRASH\"".to_string()]
}

/// The body lines for one rule over its findings (largest first).
pub fn lines_for(rule: &Rule, findings: &[&Finding], home: &str) -> Vec<String> {
    match rule.cmd {
        Cmd::Tool(c) => vec![c.to_string()],
        Cmd::Trash => findings
            .iter()
            .map(|f| match rel(&f.path, home).and_then(tools::for_rel) {
                Some(PathOverride::Tool(t)) => t.line(),
                Some(PathOverride::Manual(note)) => note.to_string(),
                None => format!("mv {} \"$TRASH\"/{}", shell_path(&f.path, home), sq(&trash_name(&f.path, home))),
            })
            .collect(),
        Cmd::Delete => findings.iter().map(|f| super::chrome_clones::script_line(&f.path)).collect(),
        Cmd::Worktree => findings
            .iter()
            .map(|f| match f.worktree.as_ref() {
                Some(w) => format!("git -C {} worktree remove {}", sq(&w.repo), shell_path(&f.path, home)),
                None => format!("# {} is not a git worktree Dossier could read; skipped.", shell_path(&f.path, home)),
            })
            .collect(),
    }
}

/// The command shown for one item: its lines, with the Trash folder defined
/// first when it moves anything.
pub fn command_for(lines: &[String], stamp: &str) -> String {
    let uses_trash = lines.iter().any(|l| l.contains("\"$TRASH\""));
    let mut out: Vec<String> = Vec::new();
    if uses_trash {
        out.extend(trash_prelude(stamp));
    }
    out.extend(lines.iter().cloned());
    out.join("\n")
}

/// Wrap a sentence into `# ` comment lines of at most ~76 columns.
fn comment(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::from("#");
    for word in text.split_whitespace() {
        if cur.len() + word.len() + 1 > 78 && cur.len() > 1 {
            lines.push(std::mem::replace(&mut cur, String::from("#")));
        }
        cur.push(' ');
        cur.push_str(word);
    }
    if cur.len() > 1 {
        lines.push(cur);
    }
    lines
}

/// One selected item for the script: the recommendation and its body lines.
pub struct ScriptItem<'a> {
    pub rec: &'a Recommendation,
    pub lines: Vec<String>,
}

/// The whole commented bash script for the selected items.
pub fn build(items: &[ScriptItem], generated: &str, stamp: &str) -> String {
    let total: u64 = items.iter().map(|i| i.rec.bytes).sum();
    let mut out = vec![
        "#!/bin/bash".to_string(),
        format!("# Dossier cleanup script, generated {generated}."),
    ];
    out.extend(comment(&format!(
        "It covers {} item{} totalling about {}. Read each step before running it. Folders are moved \
         into a dated folder in the Trash, so you can drag them back until you empty the Trash.",
        items.len(),
        if items.len() == 1 { "" } else { "s" },
        format_bytes(total)
    )));
    if items.iter().any(|i| i.rec.action == Action::Delete) {
        out.extend(comment("Old Chrome update copies are deleted for good (rm -rf), not moved to the Trash; the newest copy is kept."));
    }
    out.push("set -u".to_string());
    if items.iter().any(|i| i.lines.iter().any(|l| l.contains("\"$TRASH\""))) {
        out.extend(trash_prelude(stamp));
    }
    for item in items {
        let r = item.rec;
        out.push(String::new());
        let tier = if r.tier == Tier::Safe { "safe to remove" } else { "review first" };
        out.push(format!("# {} · {} · {}", r.title, format_bytes(r.bytes), tier));
        out.extend(comment(&r.why));
        out.extend(item.lines.iter().cloned());
    }
    out.push(String::new());
    out.join("\n")
}

#[cfg(test)]
#[path = "script_tests.rs"]
mod tests;
