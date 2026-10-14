//! Path guard: decides whether one Claude Code tool call stays inside the
//! run's worktree (read + write) and its repository's original checkout
//! (read only). Everything else on disk is off limits.
//!
//! Pure apart from `exists` / `canonicalize` lookups on the paths it checks,
//! which is how a symlink inside the worktree that points outside is caught.
//! Bash commands go through `path_guard_bash`. The verdict is enforced by a
//! PreToolUse hook (`path_hook`) and by `policy` for permission prompts.

use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use super::path_guard_bash;

/// The two folders a run may touch, canonicalised once, plus the home folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roots {
    pub worktree: PathBuf,
    pub origin: PathBuf,
    pub home: PathBuf,
}

impl Roots {
    pub fn new(worktree: &Path, origin: &Path, home: &Path) -> Roots {
        Roots { worktree: canonical(&normalize(worktree)), origin: canonical(&normalize(origin)), home: canonical(&normalize(home)) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
}

/// Why a call was refused: `target` is what the timeline shows ("~/.zshrc"),
/// `reason` finishes the sentence ("outside the worktree").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Denial {
    pub target: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Deny(Denial),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Worktree,
    Origin,
    Outside,
}

pub const OUTSIDE: &str = "outside the worktree";
pub const READ_ONLY: &str = "in the original checkout, which is read-only";
pub const UNCHECKABLE: &str = "a path Dossier cannot check";

/// Device files tools legitimately name; checked before symlinks are followed.
const DEVICES: &[&str] = &["/dev/null", "/dev/stdout", "/dev/stderr", "/dev/stdin"];
/// Settings files that could turn the guard's hook off for the next session.
const PROTECTED: &[&str] = &[".claude/settings.json", ".claude/settings.local.json"];
const READ_TOOLS: &[&str] = &["Read", "LS", "NotebookRead"];
const WRITE_TOOLS: &[&str] = &["Write", "Edit", "MultiEdit", "NotebookEdit"];
/// Input keys that hold a filesystem path in other tools (MCP included).
const PATH_KEYS: &[&str] = &["file_path", "notebook_path", "path", "directory", "dir", "cwd", "root", "out_dir"];
const PATH_LIST_KEYS: &[&str] = &["file_paths", "paths"];

pub fn deny(target: &str, reason: &str) -> Verdict {
    Verdict::Deny(Denial { target: target.chars().take(160).collect(), reason: reason.to_string() })
}

/// Remove `.` and resolve `..` without touching the disk. `..` at the root stays at the root.
pub fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Follow symlinks for the longest prefix that exists, then append the rest.
pub fn canonical(p: &Path) -> PathBuf {
    let mut existing = p.to_path_buf();
    let mut rest: Vec<std::ffi::OsString> = Vec::new();
    loop {
        if let Ok(c) = std::fs::canonicalize(&existing) {
            let mut out = c;
            for part in rest.iter().rev() {
                out.push(part);
            }
            return normalize(&out);
        }
        match (existing.file_name().map(|f| f.to_os_string()), existing.parent()) {
            (Some(name), Some(parent)) => {
                rest.push(name);
                existing = parent.to_path_buf();
            }
            _ => return p.to_path_buf(),
        }
    }
}

/// Expand `~`, `$HOME`, `$PWD` and `$CLAUDE_PROJECT_DIR`, then make the path
/// absolute against `cwd` and normalise it. None for anything else that
/// starts with a variable or names another user's home (`~bob`).
pub fn expand(raw: &str, roots: &Roots, cwd: &Path) -> Option<PathBuf> {
    let raw = raw.trim();
    let home_rest = strip_var(raw, "~").or_else(|| strip_var(raw, "$HOME")).or_else(|| strip_var(raw, "${HOME}"));
    let (base, rest): (&Path, &str) = if let Some(r) = home_rest {
        (roots.home.as_path(), r)
    } else if raw.starts_with('~') || raw.starts_with('$') {
        return expand_cwd_vars(raw, roots, cwd);
    } else if raw.starts_with('/') {
        return Some(normalize(Path::new(raw)));
    } else {
        (cwd, raw)
    };
    Some(normalize(&base.join(rest.trim_start_matches('/'))))
}

fn expand_cwd_vars(raw: &str, roots: &Roots, cwd: &Path) -> Option<PathBuf> {
    for (var, base) in [("$PWD", cwd), ("${PWD}", cwd), ("$CLAUDE_PROJECT_DIR", roots.worktree.as_path()), ("${CLAUDE_PROJECT_DIR}", roots.worktree.as_path())] {
        if let Some(r) = strip_var(raw, var) {
            return Some(normalize(&base.join(r.trim_start_matches('/'))));
        }
    }
    None
}

/// `strip_var("~/x", "~") == Some("/x")`; the prefix must end the word or be followed by `/`.
fn strip_var<'a>(raw: &'a str, var: &str) -> Option<&'a str> {
    let rest = raw.strip_prefix(var)?;
    (rest.is_empty() || rest.starts_with('/')).then_some(rest)
}

pub fn place(p: &Path, roots: &Roots) -> Place {
    if p.starts_with(&roots.worktree) {
        Place::Worktree
    } else if p.starts_with(&roots.origin) {
        Place::Origin
    } else {
        Place::Outside
    }
}

/// Short form for the timeline: the home folder becomes `~`.
pub fn display(raw: &str, roots: &Roots) -> String {
    let home = roots.home.to_string_lossy().to_string();
    match raw.strip_prefix(home.as_str()) {
        Some(rest) if !home.is_empty() && (rest.is_empty() || rest.starts_with('/')) => format!("~{rest}"),
        _ => raw.to_string(),
    }
}

/// Check one path the agent named. `Allow` when it resolves inside the
/// worktree, or inside the original checkout for a read.
pub fn check_path(raw: &str, access: Access, roots: &Roots, cwd: &Path) -> Verdict {
    let shown = display(raw, roots);
    let Some(lexical) = expand(raw, roots, cwd) else { return deny(&shown, UNCHECKABLE) };
    if DEVICES.iter().any(|d| lexical == Path::new(d)) {
        return Verdict::Allow;
    }
    let real = canonical(&lexical);
    match place(&real, roots) {
        Place::Worktree if access == Access::Write && PROTECTED.iter().any(|p| real == roots.worktree.join(p)) => {
            deny(&shown, "Claude Code settings, which agents may not change")
        }
        Place::Worktree => Verdict::Allow,
        Place::Origin if access == Access::Read => Verdict::Allow,
        Place::Origin => deny(&shown, READ_ONLY),
        Place::Outside => deny(&shown, OUTSIDE),
    }
}

/// The literal folder a glob pattern starts from, and whether a `..` follows
/// a wildcard (which cannot be resolved without expanding the glob).
pub fn glob_base(pattern: &str) -> (String, bool) {
    let meta = pattern.find(['*', '?', '[', '{']).unwrap_or(pattern.len());
    let literal = &pattern[..meta];
    let base = match literal.rfind('/') {
        Some(0) => "/".to_string(),
        Some(i) => literal[..i].to_string(),
        None if meta == pattern.len() => literal.to_string(),
        None => String::new(),
    };
    let tail_dotdot = pattern[meta..].split('/').any(|c| c == "..");
    (base, tail_dotdot)
}

fn check_glob(pattern: &str, search_root: &str, roots: &Roots, cwd: &Path) -> Verdict {
    let (base, tail_dotdot) = glob_base(pattern);
    if tail_dotdot {
        return deny(&display(pattern, roots), "a pattern that walks up with .. after a wildcard");
    }
    let joined = if base.starts_with('/') || base.starts_with('~') || base.starts_with('$') {
        base
    } else if base.is_empty() {
        search_root.to_string()
    } else {
        format!("{}/{base}", search_root.trim_end_matches('/'))
    };
    match check_path(&joined, Access::Read, roots, cwd) {
        Verdict::Allow => Verdict::Allow,
        Verdict::Deny(d) => deny(&display(pattern, roots), &d.reason),
    }
}

fn str_field<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input.get(key).and_then(Value::as_str).filter(|s| !s.trim().is_empty())
}

/// Decide one tool call. `cwd` is the session's current folder from the hook
/// input (the worktree unless the agent changed it).
pub fn check_tool(tool: &str, input: &Value, roots: &Roots, cwd: &Path) -> Verdict {
    let here = cwd.to_string_lossy().to_string();
    match tool {
        // The sandbox ignores it too (allowUnsandboxedCommands: false); refusing
        // here tells the agent why instead of silently running sandboxed.
        "Bash" if input.get("dangerouslyDisableSandbox").and_then(Value::as_bool) == Some(true) => {
            deny("dangerouslyDisableSandbox", "a request to run outside the OS sandbox, which Dossier never allows")
        }
        "Bash" => path_guard_bash::check(str_field(input, "command").unwrap_or(""), roots, cwd),
        "Glob" => {
            let root = str_field(input, "path").unwrap_or(&here);
            first_denial([check_path(root, Access::Read, roots, cwd), check_glob(str_field(input, "pattern").unwrap_or(""), root, roots, cwd)])
        }
        "Grep" => {
            let root = str_field(input, "path").unwrap_or(&here);
            let glob = str_field(input, "glob").map(|g| check_glob(g, root, roots, cwd)).unwrap_or(Verdict::Allow);
            first_denial([check_path(root, Access::Read, roots, cwd), glob])
        }
        t if READ_TOOLS.contains(&t) => check_keys(input, Access::Read, roots, cwd),
        t if WRITE_TOOLS.contains(&t) => check_keys(input, Access::Write, roots, cwd),
        _ => check_keys(input, Access::Write, roots, cwd),
    }
}

fn first_denial<const N: usize>(verdicts: [Verdict; N]) -> Verdict {
    verdicts.into_iter().find(|v| *v != Verdict::Allow).unwrap_or(Verdict::Allow)
}

/// Check every path-like input field; unknown tools are treated as writers.
fn check_keys(input: &Value, access: Access, roots: &Roots, cwd: &Path) -> Verdict {
    let singles = PATH_KEYS.iter().filter_map(|k| str_field(input, k));
    let lists = PATH_LIST_KEYS
        .iter()
        .filter_map(|k| input.get(*k).and_then(Value::as_array))
        .flat_map(|a| a.iter().filter_map(Value::as_str));
    for raw in singles.chain(lists) {
        if let v @ Verdict::Deny(_) = check_path(raw, access, roots, cwd) {
            return v;
        }
    }
    Verdict::Allow
}

/// The courtesy rule added to every run's system prompt.
pub fn prompt_rule(worktree: &str, origin: &str) -> String {
    format!(
        "Work only inside {worktree}. {origin} is the repository's original checkout: you may read it for reference but never \
         change it. Never read, list, search or modify any other path (no home folder, dotfiles, other repositories or \
         temporary folders). Dossier enforces this and refuses tool calls that leave these folders."
    )
}

/// The message Claude sees when a call is refused.
pub fn agent_message(tool: &str, d: &Denial, roots: &Roots) -> String {
    format!(
        "Dossier blocked this {tool} call: {} is {}. Work only inside {}; {} is read-only reference. Rephrase the call \
         with paths inside the worktree.",
        d.target,
        d.reason,
        roots.worktree.display(),
        roots.origin.display()
    )
}

#[cfg(test)]
#[path = "path_guard_tests.rs"]
mod tests;
