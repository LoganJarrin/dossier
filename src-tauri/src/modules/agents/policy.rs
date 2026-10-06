//! Decides which `can_use_tool` requests Dossier answers on its own and which
//! become a "needs you" permission request. The path guard runs first, so a
//! prompt for a path outside the worktree is refused, never offered.

use std::path::Path;

use serde_json::{json, Map, Value};

use super::path_guard::{self, Denial, Roots, Verdict};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Ask,
    /// Refused by the path guard; never shown to the owner.
    Deny(Denial),
}

const READ_ONLY_TOOLS: &[&str] =
    &["Read", "Glob", "Grep", "LS", "TodoWrite", "WebSearch", "WebFetch", "Task", "ToolSearch"];
const EDIT_TOOLS: &[&str] = &["Edit", "Write", "MultiEdit", "NotebookEdit"];

/// Bash commands whose first word(s) are safe to run unattended inside the worktree.
const SAFE_PREFIXES: &[&str] = &[
    "git status", "git diff", "git log", "git show", "git branch", "git add", "git commit",
    "git stash list", "git worktree list", "git rev-parse", "git ls-files", "git blame",
    "git restore --staged", "git merge-base", "git remote -v", "git fetch",
    "ls", "cat", "head", "tail", "rg", "grep", "find", "wc", "pwd", "echo", "which", "tree",
    "sed -n", "awk", "sort", "uniq", "diff", "stat", "file", "date", "env | grep", "printenv",
    "npm view", "pnpm view", "cargo search", "cargo metadata", "mkdir -p", "touch", "true",
];

/// Anything matching these is never auto-allowed, whatever the prefix.
const FORBIDDEN_FRAGMENTS: &[&str] = &[
    "sudo", "rm -rf", "xcodebuild", "xcrun", "simctl", "convex deploy", "--prod", "git push",
    "git reset --hard", "git checkout", "git clean", "curl ", "wget ", "ssh ", "scp ", "kill ",
    "ps aux", "ps -", "pkill", "launchctl", "osascript", "open ", "pnpm install", "npm install",
    "cargo build", "cargo test", "cargo check", "cargo clippy", "tsc", "vite", "next build",
    "gradle", "./gradlew", "pod install", "fastlane", "docker", "brew ", "pip ", "python ",
    "node ", "bun ", "npx ", "pnpm ", "yarn ",
];

/// A tool-call decision. `ask_edits` is true in "Ask before edits" mode;
/// `cwd` is the session's current folder (the worktree unless it changed).
pub fn decide(tool_name: &str, input: &Value, roots: &Roots, cwd: &Path, ask_edits: bool) -> Decision {
    if let Verdict::Deny(d) = path_guard::check_tool(tool_name, input, roots, cwd) {
        return Decision::Deny(d);
    }
    let worktree = roots.worktree.as_path();
    // Dossier's own help tool only records a request; the owner decides.
    if tool_name == super::help::mcp::QUALIFIED_TOOL {
        return Decision::Allow;
    }
    if tool_name == "AskUserQuestion" || tool_name == "ExitPlanMode" {
        return Decision::Ask;
    }
    if READ_ONLY_TOOLS.contains(&tool_name) {
        return Decision::Allow;
    }
    if EDIT_TOOLS.contains(&tool_name) {
        let path = input["file_path"]
            .as_str()
            .or_else(|| input["notebook_path"].as_str())
            .unwrap_or("");
        return if !ask_edits && inside(path, worktree) { Decision::Allow } else { Decision::Ask };
    }
    if tool_name == "Bash" {
        let cmd = input["command"].as_str().unwrap_or("");
        return if bash_is_safe(cmd, worktree) { Decision::Allow } else { Decision::Ask };
    }
    Decision::Ask
}

/// A path is inside the worktree when it is relative without `..` or an
/// absolute path under the worktree root.
pub fn inside(path: &str, worktree: &Path) -> bool {
    if path.is_empty() {
        return false;
    }
    let p = Path::new(path);
    if p.is_absolute() {
        return p.starts_with(worktree);
    }
    !p.components().any(|c| matches!(c, std::path::Component::ParentDir))
}

/// Split on shell separators and require every segment to match a safe prefix.
pub fn bash_is_safe(cmd: &str, worktree: &Path) -> bool {
    let cmd = cmd.trim();
    if cmd.is_empty() || cmd.len() > 2000 {
        return false;
    }
    let lower = format!("{cmd} ");
    if FORBIDDEN_FRAGMENTS.iter().any(|f| lower.contains(f)) {
        return false;
    }
    if cmd.contains('>') || cmd.contains('`') || cmd.contains("$(") || cmd.contains("<(") {
        return false;
    }
    cmd.split(|c| c == '|' || c == ';' || c == '&')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .all(|seg| segment_is_safe(seg, worktree))
}

fn segment_is_safe(seg: &str, worktree: &Path) -> bool {
    if let Some(rest) = seg.strip_prefix("cd ") {
        let target = rest.trim().trim_matches('"').trim_matches('\'');
        return inside(target, worktree) && !target.starts_with('~');
    }
    if seg.contains("..") && !seg.starts_with("git ") {
        return false;
    }
    SAFE_PREFIXES.iter().any(|p| seg == *p || seg.starts_with(&format!("{p} ")))
}

/// Allow rules for these tools also widen the OS sandbox's readable or
/// writable paths in Claude Code, so "Allow for this session" never adds them.
const FILE_RULE_TOOLS: &[&str] = &["Read", "Edit", "Write", "MultiEdit", "NotebookEdit"];

/// The CLI's `permission_suggestions` for a prompt, cut down to what "Allow
/// for this session" may send back as `updatedPermissions`: `addRules` allow
/// rules only, rebuilt with `destination: "session"` so nothing is written to
/// a settings file. Mode changes and extra directories are dropped (Dossier
/// owns the permission mode and pins `additionalDirectories` to none). None
/// when nothing is left, and for questions.
pub fn session_updates(tool: &str, suggestions: Option<&Value>) -> Option<Value> {
    if tool == "AskUserQuestion" {
        return None;
    }
    let updates: Vec<Value> = suggestions?.as_array()?.iter().filter_map(session_update).collect();
    (!updates.is_empty()).then_some(Value::Array(updates))
}

fn session_update(s: &Value) -> Option<Value> {
    if s["type"].as_str()? != "addRules" || s["behavior"].as_str()? != "allow" {
        return None;
    }
    let rules: Vec<Value> = s["rules"].as_array()?.iter().filter_map(session_rule).collect();
    (!rules.is_empty()).then(|| json!({ "type": "addRules", "rules": rules, "behavior": "allow", "destination": "session" }))
}

/// A bare `Bash` rule would allow every command for the run, including the
/// ones `FORBIDDEN_FRAGMENTS` always sends to the owner, so Bash needs a pattern.
fn session_rule(r: &Value) -> Option<Value> {
    let tool = r["toolName"].as_str().filter(|t| !t.is_empty() && !FILE_RULE_TOOLS.contains(t))?;
    let content = r["ruleContent"].as_str().filter(|c| !c.trim().is_empty());
    if tool == "Bash" && content.is_none() {
        return None;
    }
    let mut rule = Map::new();
    rule.insert("toolName".into(), Value::String(tool.to_string()));
    if let Some(content) = content {
        rule.insert("ruleContent".into(), Value::String(content.to_string()));
    }
    Some(Value::Object(rule))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn wt() -> &'static Path {
        Path::new("/Users/x/worktrees/repo-slug")
    }

    fn roots() -> Roots {
        Roots::new(wt(), Path::new("/Users/x/repo"), Path::new("/Users/x"))
    }

    fn dec(tool: &str, input: serde_json::Value, ask_edits: bool) -> Decision {
        let r = roots();
        let cwd = r.worktree.clone();
        decide(tool, &input, &r, &cwd, ask_edits)
    }

    fn denied(d: &Decision) -> bool {
        matches!(d, Decision::Deny(_))
    }

    #[test]
    fn read_tools_are_allowed_inside_and_refused_outside() {
        assert_eq!(dec("Read", json!({"file_path":"/Users/x/worktrees/repo-slug/a.rs"}), true), Decision::Allow);
        assert_eq!(dec("Read", json!({"file_path":"/Users/x/repo/README.md"}), true), Decision::Allow);
        assert_eq!(dec("Grep", json!({}), true), Decision::Allow);
        assert!(denied(&dec("Read", json!({"file_path":"/etc/hosts"}), true)));
        assert!(denied(&dec("Read", json!({"file_path":"~/.zshrc"}), false)));
    }

    #[test]
    fn edits_depend_on_mode_and_location() {
        let inside_ = json!({"file_path":"/Users/x/worktrees/repo-slug/src/a.rs"});
        assert_eq!(dec("Edit", inside_.clone(), false), Decision::Allow);
        assert_eq!(dec("Edit", inside_, true), Decision::Ask);
        assert!(denied(&dec("Write", json!({"file_path":"/Users/x/other/a.rs"}), false)));
        assert_eq!(dec("Edit", json!({"file_path":"src/a.rs"}), false), Decision::Allow);
        assert!(denied(&dec("Edit", json!({"file_path":"../a.rs"}), false)));
        assert!(denied(&dec("Write", json!({"file_path":"/Users/x/repo/a.rs"}), false)), "the original checkout is read-only");
    }

    #[test]
    fn bash_outside_the_worktree_is_refused_before_asking() {
        assert!(denied(&dec("Bash", json!({"command":"cat ~/.zshrc"}), false)));
        assert!(denied(&dec("Bash", json!({"command":"open ."}), false)));
        assert_eq!(dec("Bash", json!({"command":"git status"}), false), Decision::Allow);
    }

    #[test]
    fn bash_allowlist() {
        let ok = |c: &str| assert!(bash_is_safe(c, wt()), "{c}");
        let no = |c: &str| assert!(!bash_is_safe(c, wt()), "{c}");
        ok("git status");
        ok("git diff --stat main...HEAD");
        ok("ls -la src && cat src/main.rs | head -20");
        ok("rg -n foo src");
        ok("git add -A && git commit -m \"feat: x\"");
        ok("cd src && ls");
        no("git push origin main");
        no("rm -rf node_modules");
        no("cat a > b");
        no("xcodebuild -scheme App");
        no("pnpm install");
        no("ls $(pwd)");
        no("cd /tmp && ls");
        no("cat ../../secret");
        no("curl https://x");
        no("");
    }

    #[test]
    fn questions_and_unknown_tools_ask() {
        assert_eq!(dec("AskUserQuestion", json!({}), false), Decision::Ask);
        assert_eq!(dec("mcp__foo__bar", json!({}), false), Decision::Ask);
        assert_eq!(dec("mcp__dossier__request_help", json!({"action": "push_branch", "reason": "x"}), true), Decision::Allow);
        assert_eq!(dec("Bash", json!({"command":"git push"}), false), Decision::Ask);
    }

    #[test]
    fn session_updates_keep_only_session_allow_rules() {
        let suggestions = json!([
            {"type": "addRules", "rules": [{"toolName": "Bash", "ruleContent": "npm test:*", "extra": 1}], "behavior": "allow", "destination": "projectSettings"},
            {"type": "addRules", "rules": [{"toolName": "Edit", "ruleContent": "/etc/**"}, {"toolName": "WebFetch", "ruleContent": "domain:docs.rs"}], "behavior": "allow", "destination": "userSettings"},
            {"type": "addRules", "rules": [{"toolName": "Bash"}], "behavior": "deny", "destination": "session"},
            {"type": "setMode", "mode": "bypassPermissions", "destination": "session"},
            {"type": "addDirectories", "directories": ["/"], "destination": "session"}
        ]);
        assert_eq!(
            session_updates("Bash", Some(&suggestions)),
            Some(json!([
                {"type": "addRules", "rules": [{"toolName": "Bash", "ruleContent": "npm test:*"}], "behavior": "allow", "destination": "session"},
                {"type": "addRules", "rules": [{"toolName": "WebFetch", "ruleContent": "domain:docs.rs"}], "behavior": "allow", "destination": "session"}
            ]))
        );
    }

    #[test]
    fn session_updates_none_when_nothing_usable() {
        assert_eq!(session_updates("Bash", None), None);
        assert_eq!(session_updates("Bash", Some(&json!([]))), None);
        assert_eq!(session_updates("Edit", Some(&json!([{"type": "addRules", "rules": [{"toolName": "Edit"}], "behavior": "allow"}]))), None);
        assert_eq!(session_updates("Bash", Some(&json!([{"type": "setMode", "mode": "acceptEdits"}]))), None);
        assert_eq!(session_updates("Bash", Some(&json!([{"type": "addRules", "rules": [{"toolName": "Bash"}], "behavior": "allow"}]))), None, "never all of Bash");
        let ask = json!([{"type": "addRules", "rules": [{"toolName": "AskUserQuestion"}], "behavior": "allow"}]);
        assert_eq!(session_updates("AskUserQuestion", Some(&ask)), None);
    }
}
