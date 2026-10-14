//! Tests for `path_hook`: the settings JSON and the hook decisions.

use serde_json::{json, Value};

use super::*;
use crate::modules::agents::path_guard_fixture::Fx;

fn hook_input(tool: &str, input: Value, cwd: &str, id: &str) -> String {
    json!({
        "session_id": "s", "transcript_path": "/x", "cwd": cwd, "permission_mode": "auto",
        "hook_event_name": "PreToolUse", "tool_name": tool, "tool_input": input, "tool_use_id": id
    })
    .to_string()
}

#[test]
fn settings_register_a_fail_closed_command_hook_for_every_tool() {
    let s: Value = serde_json::from_str(&settings_json(4242, "tok", &json!({"enabled": true}))).unwrap();
    let group = &s["hooks"]["PreToolUse"][0];
    assert_eq!(group["matcher"], "*");
    let hook = &group["hooks"][0];
    assert_eq!(hook["type"], "command");
    assert_eq!(hook["timeout"], HOOK_TIMEOUT_SECS);
    let cmd = hook["command"].as_str().unwrap();
    assert!(cmd.contains("'http://127.0.0.1:4242/guard/tok'"));
    assert!(cmd.contains("--fail") && cmd.contains("--data-binary @-") && cmd.contains("--noproxy '*'"));
    assert!(cmd.trim_end().ends_with("exit 2; }"), "any curl failure must exit 2 so the call is blocked");
    assert!(CURL_MAX_SECS < HOOK_TIMEOUT_SECS, "a timed-out hook lets the call through, so curl must give up first");
    assert_eq!(s["permissions"]["additionalDirectories"], json!([]));
    assert_eq!(s["permissions"]["allow"], json!(["mcp__dossier__request_help"]), "only Dossier's own help tool is pre-allowed");
    assert_eq!(s["sandbox"], json!({"enabled": true}), "the sandbox block is passed through unchanged");
}

#[test]
fn mcp_config_points_at_the_run_token_and_maps_back_to_the_run() {
    let m: Value = serde_json::from_str(&mcp_config_json(4242, "tok")).unwrap();
    assert_eq!(m["mcpServers"]["dossier"], json!({"type": "http", "url": "http://127.0.0.1:4242/mcp/tok"}));
    let fx = Fx::new("hook-mcp");
    let lease = register(11, "thread-mcp", fx.roots.clone());
    assert_eq!(run_for(&lease.token), Some((11, "thread-mcp".to_string())));
    let token = lease.token.clone();
    drop(lease);
    assert_eq!(run_for(&token), None, "an ended run's token is refused");
    assert_eq!(run_for("unknown"), None);
}

#[test]
fn dangerously_disable_sandbox_is_refused() {
    let fx = Fx::new("hook-sandbox");
    let lease = register(9, "t", fx.roots.clone());
    let cwd = fx.wt_str();
    let no = decide(&lease.token, &hook_input("Bash", json!({"command": "ls", "dangerouslyDisableSandbox": true}), &cwd, "d1"));
    assert!(no.body.contains("\"deny\"") && no.body.contains("sandbox"));
    assert!(no.blocked.is_some());
    let ok = decide(&lease.token, &hook_input("Bash", json!({"command": "ls", "dangerouslyDisableSandbox": false}), &cwd, "d2"));
    assert_eq!(ok.body, "{}");
}

#[test]
fn decisions_allow_inside_and_deny_outside() {
    let fx = Fx::new("hook-decide");
    let lease = register(7, "thread-1", fx.roots.clone());
    let cwd = fx.wt_str();
    let ok = decide(&lease.token, &hook_input("Read", json!({"file_path": "src/a.rs"}), &cwd, "t1"));
    assert_eq!(ok, Answer { body: "{}".into(), blocked: None });
    assert!(was_seen(&lease.token, "t1"));
    assert_eq!(last_cwd(&lease.token), Some(std::path::PathBuf::from(&cwd)));

    let no = decide(&lease.token, &hook_input("Read", json!({"file_path": "~/.zshrc"}), &cwd, "t2"));
    let out: Value = serde_json::from_str(&no.body).unwrap();
    assert_eq!(out["hookSpecificOutput"]["hookEventName"], "PreToolUse");
    assert_eq!(out["hookSpecificOutput"]["permissionDecision"], "deny");
    assert!(out["hookSpecificOutput"]["permissionDecisionReason"].as_str().unwrap().contains("~/.zshrc is outside the worktree"));
    let b = no.blocked.unwrap();
    assert_eq!((b.run_id, b.thread_id.as_str()), (7, "thread-1"));
    let ev: Value = serde_json::from_str(&b.event_json).unwrap();
    assert_eq!((ev["tool"].as_str(), ev["target"].as_str(), ev["toolUseId"].as_str()), (Some("Read"), Some("~/.zshrc"), Some("t2")));
    assert!(was_seen(&lease.token, "t2"));

    let bash = decide(&lease.token, &hook_input("Bash", json!({"command": "cat /etc/hosts"}), &cwd, "t3"));
    assert!(bash.blocked.is_some());
    let mcp = decide(&lease.token, &hook_input("mcp__x__read", json!({"path": "/etc"}), &cwd, "t4"));
    assert!(mcp.blocked.is_some());
}

#[test]
fn unknown_tokens_and_bad_payloads_are_refused() {
    let fx = Fx::new("hook-refuse");
    let gone = {
        let lease = register(1, "t", fx.roots.clone());
        lease.token.clone()
    };
    let a = decide(&gone, &hook_input("Read", json!({"file_path": "src/a.rs"}), &fx.wt_str(), "x"));
    assert!(a.body.contains("\"deny\"") && a.body.contains("no longer active"));
    let lease = register(2, "t", fx.roots.clone());
    assert!(decide(&lease.token, "not json").body.contains("\"deny\""));
    let other_event = json!({"hook_event_name": "PostToolUse", "tool_name": "Read"}).to_string();
    assert_eq!(decide(&lease.token, &other_event).body, "{}");
}

#[test]
fn cwd_defaults_to_the_worktree() {
    let fx = Fx::new("hook-cwd");
    let lease = register(3, "t", fx.roots.clone());
    let body = json!({"hook_event_name": "PreToolUse", "tool_name": "Read", "tool_input": {"file_path": "src/a.rs"}, "tool_use_id": "z"});
    assert_eq!(decide(&lease.token, &body.to_string()).body, "{}");
}
