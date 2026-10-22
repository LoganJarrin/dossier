//! `/mcp/<run token>` on the hooks listener. The token is the path guard's
//! per-run token (`path_hook::register`), so it maps to exactly one live run
//! and thread and stops working when the run ends. One POST carries one
//! JSON-RPC message (or a batch); the answer is JSON, or 202 for
//! notifications. GET (an SSE stream) and DELETE are not offered.

use serde_json::Value;
use tauri::AppHandle;

use super::engine;
use super::mcp::{self, Step};
use crate::core::db::Db;
use crate::modules::agents::path_hook;

/// (HTTP status, JSON body or empty).
pub type HttpReply = (u16, String);

pub async fn handle(app: &AppHandle, db: &Db, token: &str, method: &str, body: &str) -> HttpReply {
    if method != "POST" {
        return (405, String::new());
    }
    let Some((run_id, thread_id)) = path_hook::run_for(token) else {
        let e = mcp::error(&Value::Null, mcp::INVALID_REQUEST, "this Dossier run is no longer active");
        return (404, e.to_string());
    };
    let msg: Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(_) => return (400, mcp::error(&Value::Null, mcp::PARSE_ERROR, "invalid JSON").to_string()),
    };
    let replies = match &msg {
        Value::Array(batch) => {
            let mut out = Vec::new();
            for m in batch.iter().take(20) {
                if let Some(r) = one(app, db, run_id, &thread_id, m).await {
                    out.push(r);
                }
            }
            if out.is_empty() { None } else { Some(Value::Array(out)) }
        }
        m => one(app, db, run_id, &thread_id, m).await,
    };
    match replies {
        Some(v) => (200, v.to_string()),
        None => (202, String::new()),
    }
}

async fn one(app: &AppHandle, db: &Db, run_id: i64, thread_id: &str, msg: &Value) -> Option<Value> {
    match mcp::route(msg) {
        Step::Reply(v) => Some(v),
        Step::NoReply => None,
        Step::CallTool { id, args } => {
            let (text, is_error) = engine::submit(app, db, run_id, thread_id, &args).await;
            Some(mcp::result(&id, mcp::tool_text(&text, is_error)))
        }
    }
}
