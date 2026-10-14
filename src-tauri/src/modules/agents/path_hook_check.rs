//! The guard's safety nets around the hook itself:
//! - `preflight`: refuse to start a run when a settings file switches hooks
//!   off (`disableAllHooks`, `allowManagedHooksOnly`), since the guard's hook
//!   would then never run;
//! - the tripwire: a successful result for a file or shell tool the guard
//!   never answered means hooks are not running, so the driver stops the run.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// Tools whose results must always have passed the guard first.
pub const GUARDED_TOOLS: &[&str] = &["Read", "Write", "Edit", "MultiEdit", "NotebookEdit", "Glob", "Grep", "LS", "Bash"];

/// The first settings source that would stop Claude Code from running the guard's hook.
pub fn hooks_disabled(sources: &[(String, Value)]) -> Option<String> {
    for (label, v) in sources {
        if v["disableAllHooks"] == Value::Bool(true) {
            return Some(format!(
                "{label} sets \"disableAllHooks\", which would switch off Dossier's path guard; remove it to run agents"
            ));
        }
        if v["allowManagedHooksOnly"] == Value::Bool(true) {
            return Some(format!(
                "{label} sets \"allowManagedHooksOnly\", which would switch off Dossier's path guard; agents cannot run"
            ));
        }
    }
    None
}

/// Settings files Claude Code reads for a session started in `worktree`.
pub fn settings_files(worktree: &Path, home: &Path) -> Vec<PathBuf> {
    let mut out = vec![
        home.join(".claude/settings.json"),
        home.join(".claude/settings.local.json"),
        worktree.join(".claude/settings.json"),
        worktree.join(".claude/settings.local.json"),
    ];
    if cfg!(target_os = "macos") {
        out.push(PathBuf::from("/Library/Application Support/ClaudeCode/managed-settings.json"));
    } else if cfg!(target_os = "linux") {
        out.push(PathBuf::from("/etc/claude-code/managed-settings.json"));
    }
    out
}

/// Read the settings files (missing or unreadable ones are skipped, as Claude
/// Code skips them) and refuse when one turns hooks off. Blocking I/O.
pub fn preflight(worktree: &Path, home: &Path) -> Result<(), String> {
    let sources = load_sources(settings_files(worktree, home));
    if let Some(why) = hooks_disabled(&sources) {
        return Err(why);
    }
    // Project files cannot loosen the sandbox (the CLI ignores them once
    // --settings sets allowUnsandboxedCommands: false); user and managed can.
    let trusted: Vec<(String, Value)> =
        sources.into_iter().filter(|(label, _)| !Path::new(label).starts_with(worktree)).collect();
    match super::sandbox::sandbox_blockers(&trusted, super::sandbox::platform()) {
        Some(why) => Err(why),
        None => Ok(()),
    }
}

/// Parse the settings files that exist; missing or unreadable ones are
/// skipped, as Claude Code skips them. Blocking I/O.
pub fn load_sources(files: Vec<PathBuf>) -> Vec<(String, Value)> {
    files
        .into_iter()
        .filter_map(|p| {
            let text = std::fs::read_to_string(&p).ok()?;
            let v = serde_json::from_str::<Value>(&text).ok()?;
            Some((p.display().to_string(), v))
        })
        .collect()
}

/// `(tool_use_id, is_error)` for every tool result in a stream-json `user` line.
pub fn tool_results(raw: &str) -> Vec<(String, bool)> {
    let Ok(v) = serde_json::from_str::<Value>(raw) else { return Vec::new() };
    if v["type"] != "user" {
        return Vec::new();
    }
    v["message"]["content"]
        .as_array()
        .map(|blocks| {
            blocks
                .iter()
                .filter(|b| b["type"] == "tool_result")
                .filter_map(|b| Some((b["tool_use_id"].as_str()?.to_string(), b["is_error"].as_bool().unwrap_or(false))))
                .collect()
        })
        .unwrap_or_default()
}

/// The first successful guarded tool result the guard never saw, as `(tool, id)`.
/// `pending` maps tool_use ids from assistant messages to tool names.
pub fn unguarded(raw: &str, pending: &HashMap<String, String>, seen: impl Fn(&str) -> bool) -> Option<(String, String)> {
    tool_results(raw).into_iter().find_map(|(id, is_error)| {
        let tool = pending.get(&id)?;
        (!is_error && GUARDED_TOOLS.contains(&tool.as_str()) && !seen(&id)).then(|| (tool.clone(), id))
    })
}

/// What the run's error says when the tripwire fires.
pub fn tripwire_message(tool: &str) -> String {
    format!(
        "Dossier's path guard was not consulted before a {tool} call, so the run was stopped. Check that no Claude Code \
         settings file sets \"disableAllHooks\" and that the hooks server is running, then try again."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn disabled_hooks_are_reported() {
        let ok = vec![("user".to_string(), json!({"hooks": {}})), ("project".to_string(), json!({"disableAllHooks": false}))];
        assert_eq!(hooks_disabled(&ok), None);
        let off = vec![("a".to_string(), json!({})), ("/w/.claude/settings.json".to_string(), json!({"disableAllHooks": true}))];
        assert!(hooks_disabled(&off).unwrap().starts_with("/w/.claude/settings.json sets \"disableAllHooks\""));
        let managed = vec![("managed".to_string(), json!({"allowManagedHooksOnly": true}))];
        assert!(hooks_disabled(&managed).unwrap().contains("allowManagedHooksOnly"));
    }

    #[test]
    fn preflight_reads_project_settings() {
        let dir = std::env::temp_dir().join(format!("dossier-preflight-{}", std::process::id()));
        let wt = dir.join("wt");
        std::fs::create_dir_all(wt.join(".claude")).unwrap();
        let home = dir.join("home");
        assert!(preflight(&wt, &home).is_ok());
        std::fs::write(wt.join(".claude/settings.local.json"), r#"{"disableAllHooks": true}"#).unwrap();
        assert!(preflight(&wt, &home).unwrap_err().contains("settings.local.json"));
        std::fs::write(wt.join(".claude/settings.local.json"), "not json").unwrap();
        assert!(preflight(&wt, &home).is_ok(), "an unreadable file is ignored, as Claude Code ignores it");
        std::fs::write(wt.join(".claude/settings.json"), r#"{"sandbox": {"excludedCommands": ["docker *"]}}"#).unwrap();
        assert!(preflight(&wt, &home).is_ok(), "project excludedCommands are ignored by the CLI, so they do not block");
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::write(home.join(".claude/settings.json"), r#"{"sandbox": {"excludedCommands": ["docker *"]}}"#).unwrap();
        assert!(preflight(&wt, &home).unwrap_err().contains("excludedCommands"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tripwire_finds_results_the_guard_never_saw() {
        let raw = json!({"type": "user", "message": {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "t1", "content": "ok"},
            {"type": "tool_result", "tool_use_id": "t2", "content": "denied", "is_error": true},
            {"type": "tool_result", "tool_use_id": "t3", "content": "ok"}
        ]}})
        .to_string();
        assert_eq!(tool_results(&raw).len(), 3);
        let pending: HashMap<String, String> =
            [("t1", "Read"), ("t2", "Bash"), ("t3", "WebFetch")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        assert_eq!(unguarded(&raw, &pending, |id| id == "t1"), None, "t2 failed and t3 is not a guarded tool");
        assert_eq!(unguarded(&raw, &pending, |_| false), Some(("Read".into(), "t1".into())));
        assert!(tool_results("{\"type\":\"assistant\"}").is_empty());
        assert!(tool_results("garbage").is_empty());
        assert!(tripwire_message("Read").contains("disableAllHooks"));
    }
}
