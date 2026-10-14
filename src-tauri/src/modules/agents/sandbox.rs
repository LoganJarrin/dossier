//! Claude Code's OS sandbox for every Dossier run (Seatbelt on macOS,
//! bubblewrap on Linux). The path guard (`path_hook`) checks tool calls; the
//! sandbox confines what Bash commands and the programs they start can read
//! and write, which the guard cannot see.
//!
//! Everything here is pure apart from `sandbox_exec_present` and
//! `existing_home_reads`. The block goes into the run's inline `--settings`
//! JSON next to the guard hook; see docs/research/claude-code-driving.md for
//! the schema and behaviour read from the CLI.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

/// Folders under the home folder a sandboxed command may read: toolchains,
/// git's own config, and the Claude Code folders the Bash tool itself reads
/// inside the sandbox (shell snapshots, session env, skills, plugins…).
pub const HOME_READS: &[&str] = &[
    ".cargo", ".rustup", ".nvm", ".volta", ".fnm", ".local/share/fnm", ".bun", ".deno", ".pyenv", ".rbenv",
    ".local/bin", ".local/share/pnpm", "Library/pnpm", ".npm-global", "go/bin", ".gitconfig", ".config/git",
    ".gitignore_global", ".gitignore", ".claude/shell-snapshots", ".claude/session-env", ".claude/skills",
    ".claude/plugins", ".claude/rules", ".claude/agents", ".claude/commands", ".claude/local",
];

/// Inside the original checkout's `.git`, folders and files agents may never
/// write even though the rest of `.git` is writable: hooks and config run
/// code later, outside any sandbox.
const GIT_DENY_WRITE: &[&str] = &["hooks", "config"];

/// What one run's sandbox is built from. All paths are absolute and
/// canonical (`path_guard::Roots` canonicalises them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxPaths {
    pub worktree: PathBuf,
    /// The repository's original checkout: readable, never writable, except
    /// its `.git` (git worktrees keep objects and refs there).
    pub origin: PathBuf,
    pub home: PathBuf,
    /// Dossier's agent cache root (`agent_env::cache_root`).
    pub cache_root: PathBuf,
    /// Readable folders and files under home (`HOME_READS` that exist).
    pub home_reads: Vec<PathBuf>,
}

fn s(p: &Path) -> String {
    p.to_string_lossy().to_string()
}

/// The repository's git folder: `<origin>/.git`. Commits from a worktree
/// write objects, refs and logs there.
pub fn origin_git(origin: &Path) -> PathBuf {
    origin.join(".git")
}

/// The `sandbox` block of the run's `--settings` JSON.
///
/// - `enabled` + `failIfUnavailable`: the CLI refuses to start (exit 1 and an
///   `error_during_execution` result) instead of running commands unsandboxed.
/// - `allowUnsandboxedCommands: false`: the Bash tool's
///   `dangerouslyDisableSandbox` parameter is ignored, and project settings
///   can no longer widen the sandbox (excludedCommands, allowWrite, allowRead).
/// - `autoAllowBashIfSandboxed: false`: Bash keeps the thread's normal
///   permission flow; the sandbox is a floor, not an approval.
/// - Reads: the whole home folder is denied, then the worktree, the original
///   checkout, the agent cache and the toolchain folders are re-allowed
///   (`allowRead` wins over `denyRead`). Everything outside home stays readable.
/// - Writes: the worktree (also the default as the working folder), the agent
///   cache and `<origin>/.git`, minus its hooks and config.
/// - Network: every domain, and localhost binding for test servers.
pub fn sandbox_settings(p: &SandboxPaths) -> Value {
    let git = origin_git(&p.origin);
    let mut allow_read = vec![s(&p.worktree), s(&p.origin), s(&p.cache_root)];
    allow_read.extend(p.home_reads.iter().map(|r| s(r)));
    json!({
        "enabled": true,
        "failIfUnavailable": true,
        "autoAllowBashIfSandboxed": false,
        "allowUnsandboxedCommands": false,
        "excludedCommands": [],
        "enableWeakerNestedSandbox": false,
        "enableWeakerNetworkIsolation": false,
        "allowAppleEvents": false,
        "network": { "allowedDomains": ["*"], "allowLocalBinding": true },
        "filesystem": {
            "disabled": false,
            "denyRead": [s(&p.home)],
            "allowRead": allow_read,
            "allowWrite": [s(&p.worktree), s(&p.cache_root), s(&git)],
            "denyWrite": GIT_DENY_WRITE.iter().map(|f| s(&git.join(f))).collect::<Vec<_>>(),
        }
    })
}

/// `HOME_READS` entries that exist under `home` (blocking I/O).
pub fn existing_home_reads(home: &Path) -> Vec<PathBuf> {
    HOME_READS.iter().map(|r| home.join(r)).filter(|p| p.exists()).collect()
}

/// macOS runs the sandbox through `/usr/bin/sandbox-exec`. Elsewhere the CLI
/// checks its own dependencies and refuses to start (`failIfUnavailable`).
pub fn sandbox_exec_present() -> bool {
    !cfg!(target_os = "macos") || Path::new("/usr/bin/sandbox-exec").is_file()
}

pub const NO_SANDBOX_EXEC: &str =
    "macOS's sandbox-exec (/usr/bin/sandbox-exec) is missing, so Claude Code cannot sandbox this run; Dossier does not run agents unsandboxed";

/// Settings that would loosen the sandbox from outside Dossier's control. Only
/// user and managed settings count: with `allowUnsandboxedCommands: false`
/// in `--settings`, the CLI ignores these keys in project settings.
/// `sources` are `(label, json)` for user-level and managed files only.
pub fn sandbox_blockers(sources: &[(String, Value)], platform: &str) -> Option<String> {
    for (label, v) in sources {
        let sb = &v["sandbox"];
        let non_empty = |k: &Value| k.as_array().is_some_and(|a| !a.is_empty());
        if non_empty(&sb["excludedCommands"]) {
            return Some(format!("{label} sets sandbox.excludedCommands, which run outside the sandbox; remove it to run agents"));
        }
        for key in ["allowWrite", "allowRead"] {
            if non_empty(&sb["filesystem"][key]) {
                return Some(format!("{label} sets sandbox.filesystem.{key}, which would widen every agent's sandbox; remove it to run agents"));
            }
        }
        if let Some(platforms) = sb["enabledPlatforms"].as_array() {
            if !platforms.iter().any(|x| x.as_str() == Some(platform)) {
                return Some(format!("{label} turns the sandbox off on {platform} (sandbox.enabledPlatforms); agents cannot run unsandboxed"));
            }
        }
        let widening_rule = v["permissions"]["allow"]
            .as_array()
            .and_then(|a| a.iter().filter_map(Value::as_str).find(|r| r.starts_with("Edit(") || r.starts_with("Write(")));
        if let Some(rule) = widening_rule {
            return Some(format!("{label} allows {rule}, which Claude Code also grants to sandboxed commands; remove it to run agents"));
        }
    }
    None
}

/// The platform name Claude Code uses (`macos`, `linux`, `windows`).
pub fn platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    }
}

#[cfg(test)]
#[path = "sandbox_tests.rs"]
mod tests;
