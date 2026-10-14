//! Tests for `path_guard` (non-Bash tools). Bash has its own file.

use std::path::Path;

use serde_json::json;

use super::*;
use crate::modules::agents::path_guard_fixture::{reason, target, Fx};

fn run(fx: &Fx, tool: &str, input: serde_json::Value) -> Verdict {
    check_tool(tool, &input, &fx.roots, fx.cwd())
}

#[test]
fn normalize_and_glob_base() {
    assert_eq!(normalize(Path::new("/a/b/../c/./d")), Path::new("/a/c/d"));
    assert_eq!(normalize(Path::new("/../..")), Path::new("/"));
    assert_eq!(glob_base("**/*.rs"), (String::new(), false));
    assert_eq!(glob_base("src/**/x.rs"), ("src".to_string(), false));
    assert_eq!(glob_base("/etc/*"), ("/etc".to_string(), false));
    assert_eq!(glob_base("/*"), ("/".to_string(), false));
    assert_eq!(glob_base("README.md"), ("README.md".to_string(), false));
    assert_eq!(glob_base("src/*/../../x"), ("src".to_string(), true));
}

#[test]
fn reads_inside_worktree_and_origin_are_allowed() {
    let fx = Fx::new("reads-ok");
    let wt = fx.wt_str();
    assert_eq!(run(&fx, "Read", json!({"file_path": format!("{wt}/src/a.rs")})), Verdict::Allow);
    assert_eq!(run(&fx, "Read", json!({"file_path": "src/a.rs"})), Verdict::Allow);
    assert_eq!(run(&fx, "Read", json!({"file_path": "~/worktrees/repo-a/src/a.rs"})), Verdict::Allow);
    assert_eq!(run(&fx, "Read", json!({"file_path": format!("{}/README.md", fx.origin_str())})), Verdict::Allow);
    assert_eq!(run(&fx, "LS", json!({"path": "src"})), Verdict::Allow);
    assert_eq!(run(&fx, "Read", json!({})), Verdict::Allow, "missing path defaults to cwd");
}

#[test]
fn reads_outside_are_denied_with_a_short_target() {
    let fx = Fx::new("reads-out");
    let home = fx.home.to_string_lossy().to_string();
    for p in ["~/.zshrc", "$HOME/.zshrc", "${HOME}/.zshrc", "../../.zshrc", "src/../../../.zshrc"] {
        let v = run(&fx, "Read", json!({ "file_path": p }));
        assert_eq!(reason(&v), OUTSIDE, "{p}");
    }
    let v = run(&fx, "Read", json!({"file_path": format!("{home}/.zshrc")}));
    assert_eq!(target(&v), "~/.zshrc");
    assert_eq!(reason(&run(&fx, "Read", json!({"file_path": "/etc/hosts"}))), OUTSIDE);
    assert_eq!(reason(&run(&fx, "LS", json!({"path": "~"}))), OUTSIDE);
    assert_eq!(reason(&run(&fx, "Read", json!({"file_path": "~bob/x"}))), UNCHECKABLE);
    assert_eq!(reason(&run(&fx, "Read", json!({"file_path": "$TMPDIR/x"}))), UNCHECKABLE);
    assert_eq!(reason(&run(&fx, "Read", json!({"file_path": "$HOMEBREW/x"}))), UNCHECKABLE);
}

#[test]
fn writes_into_origin_and_settings_are_denied() {
    let fx = Fx::new("writes");
    let origin = fx.origin_str();
    for tool in ["Write", "Edit", "MultiEdit"] {
        assert_eq!(reason(&run(&fx, tool, json!({"file_path": format!("{origin}/README.md")}))), READ_ONLY, "{tool}");
        assert_eq!(run(&fx, tool, json!({"file_path": "src/new/b.rs"})), Verdict::Allow, "{tool}");
    }
    assert_eq!(reason(&run(&fx, "NotebookEdit", json!({"notebook_path": "~/n.ipynb"}))), OUTSIDE);
    assert_eq!(reason(&run(&fx, "Edit", json!({"file_path": "../other/a.rs"}))), OUTSIDE);
    assert!(reason(&run(&fx, "Write", json!({"file_path": ".claude/settings.json"}))).contains("settings"));
    assert!(reason(&run(&fx, "Edit", json!({"file_path": ".claude/settings.local.json"}))).contains("settings"));
    assert_eq!(run(&fx, "Read", json!({"file_path": ".claude/settings.json"})), Verdict::Allow);
    assert_eq!(run(&fx, "Write", json!({"file_path": "/dev/null"})), Verdict::Allow);
}

#[cfg(unix)]
#[test]
fn symlinks_are_followed() {
    let fx = Fx::new("symlinks");
    assert_eq!(reason(&run(&fx, "Read", json!({"file_path": "escape/.zshrc"}))), OUTSIDE);
    assert_eq!(reason(&run(&fx, "LS", json!({"path": "escape"}))), OUTSIDE);
    assert_eq!(reason(&run(&fx, "Write", json!({"file_path": "escape/new-file"}))), OUTSIDE);
    assert_eq!(run(&fx, "Read", json!({"file_path": "inner/a.rs"})), Verdict::Allow);
}

#[test]
fn glob_and_grep_check_their_roots_and_patterns() {
    let fx = Fx::new("glob");
    let origin = fx.origin_str();
    assert_eq!(run(&fx, "Glob", json!({"pattern": "**/*.rs"})), Verdict::Allow);
    assert_eq!(run(&fx, "Glob", json!({"pattern": format!("{origin}/**/*.md")})), Verdict::Allow);
    assert_eq!(reason(&run(&fx, "Glob", json!({"pattern": "*", "path": "~"}))), OUTSIDE);
    assert_eq!(reason(&run(&fx, "Glob", json!({"pattern": "/etc/*"}))), OUTSIDE);
    assert_eq!(reason(&run(&fx, "Glob", json!({"pattern": "../**/*.rs"}))), OUTSIDE);
    assert_eq!(reason(&run(&fx, "Glob", json!({"pattern": "~/.ssh/*"}))), OUTSIDE);
    assert!(reason(&run(&fx, "Glob", json!({"pattern": "src/*/../../../x"}))).contains("walks up"));
    assert_eq!(run(&fx, "Grep", json!({"pattern": "fn"})), Verdict::Allow);
    assert_eq!(run(&fx, "Grep", json!({"pattern": "fn", "path": origin})), Verdict::Allow);
    assert_eq!(reason(&run(&fx, "Grep", json!({"pattern": "x", "path": "/"}))), OUTSIDE);
    assert_eq!(reason(&run(&fx, "Grep", json!({"pattern": "x", "glob": "../../*"}))), OUTSIDE);
}

#[test]
fn other_tools_are_checked_by_their_path_fields() {
    let fx = Fx::new("other");
    assert_eq!(run(&fx, "WebFetch", json!({"url": "https://example.com", "prompt": "x"})), Verdict::Allow);
    assert_eq!(run(&fx, "TodoWrite", json!({"todos": []})), Verdict::Allow);
    assert_eq!(reason(&run(&fx, "mcp__fs__read", json!({"path": "~/.ssh/id_ed25519"}))), OUTSIDE);
    assert_eq!(reason(&run(&fx, "mcp__x__y", json!({"file_paths": ["src/a.rs", "/etc/hosts"]}))), OUTSIDE);
    let origin_file = format!("{}/README.md", fx.origin_str());
    assert_eq!(reason(&run(&fx, "mcp__x__y", json!({"file_path": origin_file}))), READ_ONLY, "unknown tools count as writers");
}

#[test]
fn relative_paths_follow_the_session_cwd() {
    let fx = Fx::new("cwd");
    let v = check_tool("Read", &json!({"file_path": ".zshrc"}), &fx.roots, &fx.home);
    assert_eq!(reason(&v), OUTSIDE);
    let v = check_tool("Read", &json!({}), &fx.roots, &fx.home);
    assert_eq!(reason(&v), "allow", "Read without a path has nothing to read");
    let v = check_tool("Glob", &json!({"pattern": "*"}), &fx.roots, &fx.home);
    assert_eq!(reason(&v), OUTSIDE);
}

#[test]
fn messages_name_the_worktree() {
    let fx = Fx::new("msg");
    let d = Denial { target: "~/.zshrc".into(), reason: OUTSIDE.into() };
    let m = agent_message("Read", &d, &fx.roots);
    assert!(m.contains("~/.zshrc is outside the worktree"));
    assert!(m.contains(&fx.wt_str()));
    let rule = prompt_rule("/w", "/o");
    assert!(rule.contains("Work only inside /w") && rule.contains("/o is the repository's original checkout"));
    assert_eq!(display(&format!("{}/x", fx.home.display()), &fx.roots), "~/x");
    assert_eq!(display("/etc/x", &fx.roots), "/etc/x");
}
