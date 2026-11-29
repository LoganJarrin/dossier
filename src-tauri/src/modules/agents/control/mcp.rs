//! The control API as an MCP server ("streamable HTTP", JSON responses
//! only, no SSE) at `POST /mcp` on the control listener, so another Claude
//! session can add Dossier with `claude mcp add --transport http`. JSON-RPC
//! helpers are the help server's (`help::mcp`); the tools are the same
//! operations as the REST routes (`api`).

use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};

use super::api::{self, Ops};
use super::http::Response;
use crate::modules::agents::help::mcp::{self as rpc, INVALID_PARAMS, INVALID_REQUEST, METHOD_NOT_FOUND, PARSE_ERROR};

pub const TOOLS: [&str; 5] = ["dossier_list_threads", "dossier_start_thread", "dossier_send", "dossier_wait", "dossier_status"];
/// A wait through MCP defaults shorter than the REST one: clients time tool calls out.
const DEFAULT_MCP_WAIT: u64 = 300;

fn thread_prop() -> Value {
    json!({ "type": "string", "description": "The thread id from dossier_list_threads or dossier_start_thread (a unique prefix of 4+ characters also works)." })
}

pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "dossier_list_threads",
            "title": "List Dossier threads",
            "description": "List the owner's Dossier agent threads (unarchived, pinned first, then most recently active) and the repository names a new thread can start in.",
            "inputSchema": {
                "type": "object",
                "properties": { "repo": { "type": "string", "description": "Only this repository's threads." } },
                "additionalProperties": false
            }
        },
        {
            "name": "dossier_start_thread",
            "title": "Start a Dossier thread",
            "description": "Start a new agent thread in one of the owner's repositories: Dossier makes a fresh git worktree and queues the first run (subject to its usage guard and concurrency cap). Returns the thread; follow it with dossier_wait or dossier_status. Permission prompts are answered by the owner in Dossier, never through this server.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "repo": { "type": "string", "description": "Repository name, as dossier_list_threads lists it." },
                    "prompt": { "type": "string", "maxLength": 60000, "description": "What the agent should do." },
                    "model": { "type": "string", "enum": ["auto", "opus", "fable"], "description": "Omit for the repository's default." },
                    "mode": { "type": "string", "enum": ["auto", "manual", "acceptEdits", "plan"], "description": "Permission mode; omit for the owner's default." },
                    "effort": { "type": "string", "enum": ["low", "medium", "high", "max"], "description": "Reasoning effort; omit for the default." },
                    "base": { "type": "string", "description": "Branch the worktree starts from; omit for the default branch." }
                },
                "required": ["repo", "prompt"],
                "additionalProperties": false
            }
        },
        {
            "name": "dossier_send",
            "title": "Message a Dossier thread",
            "description": "Send a follow-up message to a thread: delivered to its running agent, or queued as a new run that resumes the session.",
            "inputSchema": {
                "type": "object",
                "properties": { "thread": thread_prop(), "message": { "type": "string", "maxLength": 60000 } },
                "required": ["thread", "message"],
                "additionalProperties": false
            }
        },
        {
            "name": "dossier_wait",
            "title": "Wait for a Dossier thread",
            "description": "Wait until the thread's run finishes (done, failed or cancelled), stops to wait for the owner, or the timeout passes. Returns its status with the latest result text and timedOut.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "thread": thread_prop(),
                    "timeoutSeconds": { "type": "integer", "minimum": 1, "maximum": 600, "description": "Default 300." }
                },
                "required": ["thread"],
                "additionalProperties": false
            }
        },
        {
            "name": "dossier_status",
            "title": "Dossier thread status",
            "description": "A thread's state, its latest run (result text or error) and the last successful result.",
            "inputSchema": {
                "type": "object",
                "properties": { "thread": thread_prop() },
                "required": ["thread"],
                "additionalProperties": false
            }
        }
    ])
}

/// What one JSON-RPC message needs.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Reply(Value),
    NoReply,
    Call { id: Value, name: String, args: Value },
}

fn initialize(id: &Value, params: &Value) -> Value {
    rpc::result(
        id,
        json!({
            "protocolVersion": rpc::protocol_for(params["protocolVersion"].as_str()),
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": { "name": "dossier", "version": env!("CARGO_PKG_VERSION") },
            "instructions": "Dossier runs the owner's coding agents in git worktrees. List threads, start one, message it, and wait for its result. Approvals stay with the owner in the Dossier app."
        }),
    )
}

pub fn route(msg: &Value) -> Step {
    if !msg.is_object() || msg["jsonrpc"] != "2.0" {
        return Step::Reply(rpc::error(&Value::Null, INVALID_REQUEST, "expected a JSON-RPC 2.0 message"));
    }
    let Some(method) = msg["method"].as_str() else { return Step::NoReply };
    let Some(id) = msg.get("id").filter(|v| v.is_string() || v.is_number()).cloned() else { return Step::NoReply };
    match method {
        "initialize" => Step::Reply(initialize(&id, &msg["params"])),
        "ping" => Step::Reply(rpc::result(&id, json!({}))),
        "tools/list" => Step::Reply(rpc::result(&id, json!({ "tools": tool_definitions() }))),
        "tools/call" => {
            let params = &msg["params"];
            let name = params["name"].as_str().unwrap_or("");
            if !TOOLS.contains(&name) {
                return Step::Reply(rpc::error(&id, INVALID_PARAMS, "unknown tool"));
            }
            let args = if params["arguments"].is_object() { params["arguments"].clone() } else { json!({}) };
            Step::Call { id, name: name.to_string(), args }
        }
        "resources/list" => Step::Reply(rpc::result(&id, json!({ "resources": [] }))),
        "prompts/list" => Step::Reply(rpc::result(&id, json!({ "prompts": [] }))),
        _ => Step::Reply(rpc::error(&id, METHOD_NOT_FOUND, "method not found")),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    #[serde(default)]
    repo: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ThreadArgs {
    thread: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SendArgs {
    thread: String,
    message: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct WaitArgs {
    thread: String,
    #[serde(default)]
    timeout_seconds: Option<u64>,
}

/// Run one tool; the text is pretty JSON, or the error message.
pub async fn call<O: Ops>(ops: &O, name: &str, args: &Value) -> (String, bool) {
    let r = match name {
        "dossier_list_threads" => match api::parse_args::<ListArgs>(args) {
            Ok(a) => {
                ops.db()
                    .read(move |c| {
                        let repos: Vec<Value> = api::repos_sync(c)?
                            .as_array()
                            .map(|v| v.iter().filter(|r| r["enabled"] == true).map(|r| r["name"].clone()).collect())
                            .unwrap_or_default();
                        Ok(json!({ "repos": repos, "threads": api::threads_sync(c, a.repo.as_deref())? }))
                    })
                    .await
            }
            Err(e) => Err(e),
        },
        "dossier_start_thread" => api::start(ops, args).await,
        "dossier_send" => match api::parse_args::<SendArgs>(args) {
            Ok(a) => api::send(ops, &a.thread, a.message).await,
            Err(e) => Err(e),
        },
        "dossier_wait" => match api::parse_args::<WaitArgs>(args) {
            Ok(a) => {
                let secs = a.timeout_seconds.unwrap_or(DEFAULT_MCP_WAIT).clamp(1, api::MAX_WAIT.as_secs());
                api::wait(ops, &a.thread, Duration::from_secs(secs), api::POLL).await
            }
            Err(e) => Err(e),
        },
        "dossier_status" => match api::parse_args::<ThreadArgs>(args) {
            Ok(a) => api::status(ops, &a.thread).await,
            Err(e) => Err(e),
        },
        _ => return ("unknown tool".into(), true),
    };
    match r {
        Ok(v) => (serde_json::to_string_pretty(&v).unwrap_or_else(|_| v.to_string()), false),
        Err(e) => (e.to_string(), true),
    }
}

async fn one<O: Ops>(ops: &O, msg: &Value) -> Option<Value> {
    match route(msg) {
        Step::Reply(v) => Some(v),
        Step::NoReply => None,
        Step::Call { id, name, args } => {
            let (text, is_error) = call(ops, &name, &args).await;
            Some(rpc::result(&id, rpc::tool_text(&text, is_error)))
        }
    }
}

/// One POST: a JSON-RPC message or a batch (at most 20). 202 when nothing needs an answer.
pub async fn handle<O: Ops>(ops: &O, body: &str) -> Response {
    let msg: Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(_) => return Response::json(400, &rpc::error(&Value::Null, PARSE_ERROR, "invalid JSON")),
    };
    let replies = match &msg {
        Value::Array(batch) => {
            let mut out = Vec::new();
            for m in batch.iter().take(20) {
                if let Some(r) = one(ops, m).await {
                    out.push(r);
                }
            }
            if out.is_empty() { None } else { Some(Value::Array(out)) }
        }
        m => one(ops, m).await,
    };
    match replies {
        Some(v) => Response::json(200, &v),
        None => Response::empty(202),
    }
}
