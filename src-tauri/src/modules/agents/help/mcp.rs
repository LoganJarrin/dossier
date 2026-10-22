//! A minimal MCP server ("streamable HTTP", JSON responses only, no SSE) for
//! the `request_help` tool, served by the hooks listener at
//! `/mcp/<run token>`. Pure JSON-RPC 2.0 routing lives here; the tool call
//! itself is `mcp_http::handle` → `engine::submit`.

use serde_json::{json, Value};

pub const SERVER_NAME: &str = "dossier";
pub const TOOL_NAME: &str = "request_help";
/// The name Claude Code gives the tool (`mcp__<server>__<tool>`).
pub const QUALIFIED_TOOL: &str = "mcp__dossier__request_help";
const LATEST_PROTOCOL: &str = "2025-06-18";

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;

/// What one JSON-RPC message needs.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// A complete response.
    Reply(Value),
    /// A notification or response from the client: nothing to send.
    NoReply,
    /// `tools/call` for `request_help` with its arguments.
    CallTool { id: Value, args: Value },
}

pub fn result(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

pub fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// A tool result with one text block.
pub fn tool_text(text: &str, is_error: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
}

/// Echo the client's protocol version when it looks like one (`YYYY-MM-DD`).
pub fn protocol_for(requested: Option<&str>) -> String {
    match requested {
        Some(v) if v.len() == 10 && v.chars().all(|c| c.is_ascii_digit() || c == '-') => v.to_string(),
        _ => LATEST_PROTOCOL.to_string(),
    }
}

pub fn tool_definition() -> Value {
    json!({
        "name": TOOL_NAME,
        "title": "Ask Dossier or the owner for help",
        "description": "Use this when the sandbox blocks something you need: pushing the branch, a Vercel preview, a local \
preview (the dev server run outside the sandbox, available even when the repo is not on Vercel), opening a pull request, \
reading this repository's GitHub data (CI runs, logs, PRs, checks), a question for the owner, or a manual step only the \
owner can do (signing in, setting an environment variable in a service, installing a plugin, approving on a website). \
Do not look for workarounds. The call returns at once; then finish your turn with a short summary, and Dossier resumes \
this thread with the result. Auto-approved GitHub reads may return their answer directly.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["push_branch", "preview_deploy", "local_preview", "open_pr", "github_read", "question", "manual"],
                    "description": "push_branch: push this thread's branch. preview_deploy: push, then wait for the Vercel preview. local_preview: run the dev server from this worktree outside the sandbox and get its localhost URL. open_pr: push and open a draft pull request. github_read: read GitHub data for this repository. question: ask the owner. manual: something only the owner can do by hand."
                },
                "reason": { "type": "string", "maxLength": 2000, "description": "What you need and why (for question: the question; for manual: the exact steps)." },
                "details": { "type": "string", "maxLength": 4000, "description": "Optional context: error output, what you tried." },
                "api_path": { "type": "string", "maxLength": 300, "description": "github_read: a GET path under repos/<owner>/<repo>/ for this repository, e.g. repos/<owner>/<repo>/actions/runs?branch=<branch>&per_page=5. Allowed: actions/runs, actions/jobs, actions/workflows, pulls, issues, commits, check-runs, check-suites, deployments, contents, branches, compare, releases." },
                "run_id": { "type": "integer", "description": "github_read: a workflow run id whose failed-step log to read (instead of api_path)." }
            },
            "required": ["action", "reason"],
            "additionalProperties": false
        }
    })
}

fn initialize(id: &Value, params: &Value) -> Value {
    let version = protocol_for(params["protocolVersion"].as_str());
    result(
        id,
        json!({
            "protocolVersion": version,
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": { "name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION") },
            "instructions": "Dossier's help desk for sandboxed agents. Call request_help when the sandbox blocks you, then finish your turn."
        }),
    )
}

pub fn route(msg: &Value) -> Step {
    if !msg.is_object() || msg["jsonrpc"] != "2.0" {
        return Step::Reply(error(&Value::Null, INVALID_REQUEST, "expected a JSON-RPC 2.0 message"));
    }
    let Some(method) = msg["method"].as_str() else {
        // A response to a server request; Dossier never sends any.
        return Step::NoReply;
    };
    let Some(id) = msg.get("id").filter(|v| v.is_string() || v.is_number()).cloned() else {
        return Step::NoReply; // notifications/initialized, notifications/cancelled, …
    };
    match method {
        "initialize" => Step::Reply(initialize(&id, &msg["params"])),
        "ping" => Step::Reply(result(&id, json!({}))),
        "tools/list" => Step::Reply(result(&id, json!({ "tools": [tool_definition()] }))),
        "tools/call" => {
            let params = &msg["params"];
            if params["name"].as_str() != Some(TOOL_NAME) {
                return Step::Reply(error(&id, INVALID_PARAMS, "unknown tool"));
            }
            let args = if params["arguments"].is_object() { params["arguments"].clone() } else { json!({}) };
            Step::CallTool { id, args }
        }
        "resources/list" => Step::Reply(result(&id, json!({ "resources": [] }))),
        "prompts/list" => Step::Reply(result(&id, json!({ "prompts": [] }))),
        _ => Step::Reply(error(&id, METHOD_NOT_FOUND, "method not found")),
    }
}

#[cfg(test)]
#[path = "mcp_tests.rs"]
mod tests;
