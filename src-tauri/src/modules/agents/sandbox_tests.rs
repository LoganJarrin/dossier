//! Tests for `sandbox`: the settings block and the settings that would loosen it.

use std::path::PathBuf;

use serde_json::{json, Value};

use super::*;

fn paths() -> SandboxPaths {
    SandboxPaths {
        worktree: PathBuf::from("/Users/o/worktrees/app-x"),
        origin: PathBuf::from("/Users/o/app"),
        home: PathBuf::from("/Users/o"),
        cache_root: PathBuf::from("/Users/o/Library/Caches/com.example.dossier/agent-cache"),
        home_reads: vec![PathBuf::from("/Users/o/.cargo"), PathBuf::from("/Users/o/.claude/shell-snapshots")],
    }
}

fn strings(v: &Value) -> Vec<&str> {
    v.as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect()
}

#[test]
fn sandbox_is_on_fails_closed_and_has_no_escape_hatch() {
    let sb = sandbox_settings(&paths());
    assert_eq!(sb["enabled"], true);
    assert_eq!(sb["failIfUnavailable"], true, "an unavailable sandbox must stop the run");
    assert_eq!(sb["allowUnsandboxedCommands"], false, "dangerouslyDisableSandbox must be ignored");
    assert_eq!(sb["autoAllowBashIfSandboxed"], false, "the thread's permission mode still decides Bash");
    assert_eq!(sb["excludedCommands"], json!([]));
    assert_eq!(sb["allowAppleEvents"], false);
    assert_eq!(sb["enableWeakerNestedSandbox"], false);
    assert_eq!(sb["enableWeakerNetworkIsolation"], false);
    assert_eq!(sb["filesystem"]["disabled"], false);
}

#[test]
fn reads_deny_home_and_reopen_only_what_runs_need() {
    let fs = &sandbox_settings(&paths())["filesystem"];
    assert_eq!(strings(&fs["denyRead"]), vec!["/Users/o"]);
    let reads = strings(&fs["allowRead"]);
    assert_eq!(
        reads,
        vec![
            "/Users/o/worktrees/app-x",
            "/Users/o/app",
            "/Users/o/Library/Caches/com.example.dossier/agent-cache",
            "/Users/o/.cargo",
            "/Users/o/.claude/shell-snapshots",
        ]
    );
}

#[test]
fn writes_are_the_worktree_cache_and_git_folder_without_hooks_or_config() {
    let fs = &sandbox_settings(&paths())["filesystem"];
    assert_eq!(
        strings(&fs["allowWrite"]),
        vec!["/Users/o/worktrees/app-x", "/Users/o/Library/Caches/com.example.dossier/agent-cache", "/Users/o/app/.git"]
    );
    assert_eq!(strings(&fs["denyWrite"]), vec!["/Users/o/app/.git/hooks", "/Users/o/app/.git/config"]);
    assert!(!strings(&fs["allowWrite"]).contains(&"/Users/o/app"), "the original checkout stays read-only");
}

#[test]
fn network_is_open_for_registries() {
    let net = &sandbox_settings(&paths())["network"];
    assert_eq!(net["allowedDomains"], json!(["*"]));
    assert_eq!(net["allowLocalBinding"], true);
}

#[test]
fn loosening_settings_block_runs() {
    let ok = vec![("user".to_string(), json!({"sandbox": {"excludedCommands": []}, "permissions": {"allow": ["Bash(ls:*)"]}}))];
    assert_eq!(sandbox_blockers(&ok, "macos"), None);
    let excluded = vec![("~/.claude/settings.json".to_string(), json!({"sandbox": {"excludedCommands": ["docker *"]}}))];
    assert!(sandbox_blockers(&excluded, "macos").unwrap().contains("excludedCommands"));
    let widen = vec![("u".to_string(), json!({"sandbox": {"filesystem": {"allowRead": ["~/.ssh"]}}}))];
    assert!(sandbox_blockers(&widen, "macos").unwrap().contains("allowRead"));
    let edit = vec![("u".to_string(), json!({"permissions": {"allow": ["Edit(~/notes/**)"]}}))];
    assert!(sandbox_blockers(&edit, "macos").unwrap().contains("Edit(~/notes/**)"));
    let platforms = vec![("managed".to_string(), json!({"sandbox": {"enabledPlatforms": ["linux"]}}))];
    assert!(sandbox_blockers(&platforms, "macos").unwrap().contains("enabledPlatforms"));
    assert_eq!(sandbox_blockers(&platforms, "linux"), None);
}

#[test]
fn home_reads_cover_toolchains_and_claude_bash_needs() {
    for r in [".cargo", ".rustup", "Library/pnpm", ".gitconfig", ".claude/shell-snapshots", ".claude/session-env"] {
        assert!(HOME_READS.contains(&r), "{r} missing");
    }
    assert!(!HOME_READS.iter().any(|r| r.starts_with(".ssh") || *r == ".claude"), "no secrets or all of ~/.claude");
    let dir = std::env::temp_dir().join(format!("dossier-sb-home-{}", std::process::id()));
    std::fs::create_dir_all(dir.join(".cargo")).unwrap();
    assert_eq!(existing_home_reads(&dir), vec![dir.join(".cargo")]);
    let _ = std::fs::remove_dir_all(&dir);
}
