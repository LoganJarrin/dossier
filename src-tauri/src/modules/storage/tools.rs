//! The only commands Dossier runs itself (pure). Each is a fixed program and
//! fixed arguments keyed by rule id or by a path, never a string from the UI.
//! The script shows the same commands, so what the owner copies and what the
//! app runs cannot drift apart (a test checks it).

/// A program and its arguments, run without a shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tool {
    /// A bare program name, resolved from fixed folders (see `exec`).
    pub bin: &'static str,
    pub args: &'static [&'static str],
    /// Run only when this check succeeds first (a bare program and arguments),
    /// so a missing Xcode never pops the "install developer tools" dialog.
    pub requires: Option<(&'static str, &'static [&'static str])>,
}

impl Tool {
    /// The command line as the script prints it.
    pub fn line(&self) -> String {
        std::iter::once(self.bin).chain(self.args.iter().copied()).collect::<Vec<_>>().join(" ")
    }
}

const fn tool(bin: &'static str, args: &'static [&'static str]) -> Tool {
    Tool { bin, args, requires: None }
}

/// Whole-item commands for the rules whose `cmd` is `Cmd::Tool`.
pub const RULE_TOOLS: &[(&str, Tool)] = &[
    ("npm_cache", tool("npm", &["cache", "clean", "--force"])),
    ("pnpm_store", tool("pnpm", &["store", "prune"])),
    ("homebrew_cache", tool("brew", &["cleanup", "-s"])),
    (
        "simulator_devices",
        Tool {
            bin: "xcrun",
            args: &["simctl", "delete", "unavailable"],
            requires: Some(("xcode-select", &["-p"])),
        },
    ),
];

/// How one path inside a Trash item is handled instead of a plain move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathOverride {
    /// The tool's own command; moved to the Trash if the tool is not installed.
    Tool(Tool),
    /// Never run by Dossier; the script carries this comment instead.
    Manual(&'static str),
}

/// Paths (relative to home) with a better way than a move to the Trash.
pub const PATH_OVERRIDES: &[(&str, PathOverride)] = &[
    (".cache/uv", PathOverride::Tool(tool("uv", &["cache", "clean"]))),
    (
        ".ollama/models",
        PathOverride::Manual(
            "# Ollama manages its own models: list them with `ollama list`, then remove each one with `ollama rm <name>`.",
        ),
    ),
    (
        "Library/Application Support/Google/Chrome/OptGuideOnDeviceModel",
        PathOverride::Manual(
            "# Chrome's on-device Gemini Nano model. Chrome downloads it again unless you first turn off\n# Settings > System > On-device AI (or chrome://flags > Optimization Guide On Device Model > Disabled),\n# quit Chrome, then move this folder to the Trash.",
        ),
    ),
];

pub fn for_rule(id: &str) -> Option<Tool> {
    RULE_TOOLS.iter().find(|(r, _)| *r == id).map(|(_, t)| *t)
}

pub fn for_rel(rel: &str) -> Option<PathOverride> {
    PATH_OVERRIDES.iter().find(|(p, _)| *p == rel).map(|(_, o)| *o)
}

/// An absolute path inside home that only the owner may clean up.
pub fn is_manual(path: &str, home: &str) -> bool {
    let rel = path.strip_prefix(home).and_then(|r| r.strip_prefix('/'));
    matches!(rel.and_then(for_rel), Some(PathOverride::Manual(_)))
}

/// Program names Dossier may look up; anything else is refused before a lookup.
pub fn is_known_bin(bin: &str) -> bool {
    RULE_TOOLS.iter().any(|(_, t)| t.bin == bin || t.requires.is_some_and(|(b, _)| b == bin))
        || PATH_OVERRIDES.iter().any(|(_, o)| matches!(o, PathOverride::Tool(t) if t.bin == bin))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::storage::rules::{find, Cmd, RULES};

    #[test]
    fn every_tool_rule_has_exactly_the_scripted_command() {
        for r in RULES {
            if let Cmd::Tool(line) = r.cmd {
                let t = for_rule(r.id).unwrap_or_else(|| panic!("{} has no allowlisted command", r.id));
                assert_eq!(t.line(), line, "{} runs what the script shows", r.id);
            }
        }
        for (id, _) in RULE_TOOLS {
            assert!(matches!(find(id).map(|r| r.cmd), Some(Cmd::Tool(_))), "{id} is a tool rule");
        }
    }

    #[test]
    fn allowlist_is_plain_program_names() {
        for (_, t) in RULE_TOOLS {
            assert!(t.bin.chars().all(|c| c.is_ascii_lowercase() || c == '-'), "{}", t.bin);
            assert!(t.args.iter().all(|a| !a.contains(['/', ';', '&', '|', '$', '`'])));
        }
        assert!(is_known_bin("brew") && is_known_bin("uv") && is_known_bin("xcode-select"));
        assert!(!is_known_bin("rm") && !is_known_bin("sh") && !is_known_bin("npm;rm"));
    }

    #[test]
    fn overrides() {
        assert_eq!(for_rel(".cache/uv").map(|o| matches!(o, PathOverride::Tool(_))), Some(true));
        assert!(is_manual("/Users/o/.ollama/models", "/Users/o"));
        assert!(is_manual("/Users/o/Library/Application Support/Google/Chrome/OptGuideOnDeviceModel", "/Users/o"));
        assert!(!is_manual("/Users/o/.cache/uv", "/Users/o"));
        assert!(!is_manual("/Users/o/.lmstudio/models", "/Users/o"));
        assert_eq!(for_rule("simulator_devices").and_then(|t| t.requires).map(|r| r.0), Some("xcode-select"));
    }
}
