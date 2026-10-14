//! Enforcement of the path guard for every Dossier run, whatever its
//! permission mode: each spawned `claude -p` gets a PreToolUse hook (matcher
//! `*`, so every tool including MCP) through `--settings '<json>'`.
//!
//! The hook is a `command` hook that POSTs the hook input to Dossier's
//! loopback hooks server at `/guard/<run token>` with curl. Claude Code treats
//! an HTTP hook that cannot be reached as a non-blocking error (the tool runs
//! anyway), but a command hook that exits 2 blocks the call, so the curl
//! command exits 2 whenever Dossier does not answer: the guard fails closed.
//! The server answers `{}` (no opinion, normal permission flow continues) or
//! a PreToolUse `deny` with a reason for the agent.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use serde_json::{json, Value};

use super::path_guard::{self, Denial, Roots, Verdict};

/// Claude Code kills a hook after this many seconds and then lets the call
/// through, so curl must give up well before it.
pub const HOOK_TIMEOUT_SECS: u64 = 60;
const CURL_MAX_SECS: u64 = 30;

struct GuardRun {
    run_id: i64,
    thread_id: String,
    roots: Roots,
    /// tool_use ids the guard has answered (allowed or denied).
    seen: HashSet<String>,
    /// The session's current folder from the latest hook input.
    cwd: Option<PathBuf>,
}

fn registry() -> &'static Mutex<HashMap<String, GuardRun>> {
    static REG: OnceLock<Mutex<HashMap<String, GuardRun>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

/// A live run's registration; dropping it unregisters the run, after which
/// its hook token is refused.
pub struct Lease {
    pub token: String,
}

impl Drop for Lease {
    fn drop(&mut self) {
        if let Ok(mut r) = registry().lock() {
            r.remove(&self.token);
        }
    }
}

pub fn register(run_id: i64, thread_id: &str, roots: Roots) -> Lease {
    let token = uuid::Uuid::new_v4().simple().to_string();
    if let Ok(mut r) = registry().lock() {
        r.insert(token.clone(), GuardRun { run_id, thread_id: thread_id.to_string(), roots, seen: HashSet::new(), cwd: None });
    }
    Lease { token }
}

/// Whether the guard answered the hook for this tool call.
pub fn was_seen(token: &str, tool_use_id: &str) -> bool {
    registry().lock().map(|r| r.get(token).is_some_and(|g| g.seen.contains(tool_use_id))).unwrap_or(false)
}

/// The live run behind a token: `(run id, thread id)`. Used by the help
/// requests MCP endpoint (`/mcp/<token>`); None once the run has ended.
pub fn run_for(token: &str) -> Option<(i64, String)> {
    registry().lock().ok().and_then(|r| r.get(token).map(|g| (g.run_id, g.thread_id.clone())))
}

/// The session's current folder as last reported by a hook (permission
/// prompts do not carry it).
pub fn last_cwd(token: &str) -> Option<PathBuf> {
    registry().lock().ok().and_then(|r| r.get(token).and_then(|g| g.cwd.clone()))
}

/// The shell command Claude Code runs for every PreToolUse hook.
pub fn hook_command(port: u16, token: &str) -> String {
    format!(
        "curl -sS --fail --noproxy '*' --connect-timeout 5 --max-time {CURL_MAX_SECS} -X POST \
         -H 'Content-Type: application/json' -H 'Expect:' --data-binary @- 'http://127.0.0.1:{port}/guard/{token}' \
         || {{ echo 'Dossier path guard did not answer, so this tool call is refused. Try again in a moment.' >&2; exit 2; }}"
    )
}

/// The `--settings` JSON for one run: the guard hook, no extra directories,
/// the help requests tool allowed without a prompt, and the OS sandbox block
/// (`sandbox::sandbox_settings`).
pub fn settings_json(port: u16, token: &str, sandbox: &Value) -> String {
    json!({
        "hooks": {
            "PreToolUse": [{
                "matcher": "*",
                "hooks": [{ "type": "command", "command": hook_command(port, token), "timeout": HOOK_TIMEOUT_SECS }]
            }]
        },
        "permissions": { "additionalDirectories": [], "allow": [super::help::mcp::QUALIFIED_TOOL] },
        "sandbox": sandbox
    })
    .to_string()
}

/// The `--mcp-config` JSON for one run: Dossier's help requests server on
/// the loopback hooks listener, keyed by the run's token. MCP calls are made
/// by the CLI process itself, not from the sandboxed Bash tool.
pub fn mcp_config_json(port: u16, token: &str) -> String {
    json!({
        "mcpServers": {
            "dossier": { "type": "http", "url": format!("http://127.0.0.1:{port}/mcp/{token}") }
        }
    })
    .to_string()
}

/// A refusal to report to the run's timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct Blocked {
    pub run_id: i64,
    pub thread_id: String,
    /// `{tool, target, reason, toolUseId, message}` for an `agents_events` row (kind `guard`, subtype `blocked`).
    pub event_json: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    /// Hook output for Claude Code.
    pub body: String,
    pub blocked: Option<Blocked>,
}

pub fn deny_output(message: &str) -> String {
    json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": message
        }
    })
    .to_string()
}

pub fn event_json(tool: &str, d: &Denial, tool_use_id: &str, message: &str) -> String {
    json!({ "tool": tool, "target": d.target, "reason": d.reason, "toolUseId": tool_use_id, "message": message }).to_string()
}

/// Decide one hook call for the run behind `token`. Unknown tokens and
/// unreadable payloads are refused.
pub fn decide(token: &str, body: &str) -> Answer {
    let refuse = |m: &str| Answer { body: deny_output(m), blocked: None };
    let Ok(v) = serde_json::from_str::<Value>(body) else { return refuse("Dossier could not read this tool call, so it is refused.") };
    if v["hook_event_name"].as_str().is_some_and(|e| e != "PreToolUse") {
        return Answer { body: "{}".into(), blocked: None };
    }
    let tool = v["tool_name"].as_str().unwrap_or("");
    let tool_use_id = v["tool_use_id"].as_str().unwrap_or("").to_string();
    let empty = json!({});
    let input = if v["tool_input"].is_object() { &v["tool_input"] } else { &empty };
    let reported_cwd = v["cwd"].as_str().filter(|c| !c.is_empty()).map(PathBuf::from);
    let (run_id, thread_id, roots) = {
        let Ok(mut reg) = registry().lock() else { return refuse("Dossier's path guard is unavailable, so this tool call is refused.") };
        let Some(run) = reg.get_mut(token) else { return refuse("This Dossier run is no longer active, so its tool calls are refused.") };
        if !tool_use_id.is_empty() {
            run.seen.insert(tool_use_id.clone());
        }
        if reported_cwd.is_some() {
            run.cwd = reported_cwd.clone();
        }
        (run.run_id, run.thread_id.clone(), run.roots.clone())
    };
    let cwd = reported_cwd.unwrap_or_else(|| roots.worktree.clone());
    match path_guard::check_tool(tool, input, &roots, &cwd) {
        Verdict::Allow => Answer { body: "{}".into(), blocked: None },
        Verdict::Deny(d) => {
            let message = path_guard::agent_message(tool, &d, &roots);
            let event_json = event_json(tool, &d, &tool_use_id, &message);
            Answer { body: deny_output(&message), blocked: Some(Blocked { run_id, thread_id, event_json }) }
        }
    }
}

/// Answer a `/guard/<token>` request from the hooks server and hand any
/// refusal to the run's driver so it lands in the timeline.
pub async fn handle(app: &tauri::AppHandle, token: String, body: String) -> String {
    use tauri::Manager;
    let answer = match tokio::task::spawn_blocking(move || decide(&token, &body)).await {
        Ok(a) => a,
        Err(e) => {
            log::warn!("path guard: decision task failed: {e}");
            return deny_output("Dossier's path guard failed on this tool call, so it is refused.");
        }
    };
    if let Some(b) = &answer.blocked {
        let delivered = app.try_state::<super::AgentsState>().is_some_and(|st| {
            st.supervisor.live_run(&b.thread_id) == Some(b.run_id)
                && st.supervisor.send(&b.thread_id, super::driver::DriverMsg::Blocked(b.event_json.clone()))
        });
        if !delivered {
            log::warn!("path guard: run {} blocked a call but its driver is gone", b.run_id);
        }
    }
    answer.body
}

#[cfg(test)]
#[path = "path_hook_tests.rs"]
mod tests;
