//! Loopback HTTP listener that receives Claude Code HTTP hooks (Stop,
//! SessionEnd, Notification, PermissionRequest) and records remote sessions,
//! answers the path guard's PreToolUse hook at `/guard/<run token>`
//! (see `path_hook`) and serves the help requests MCP endpoint at
//! `/mcp/<run token>` (see `help::mcp_http`). Hand-rolled minimal HTTP/1.1:
//! one request per connection, JSON body.

use std::path::Path;

use rusqlite::{params, OptionalExtension};
use serde_json::Value;
use tauri::AppHandle;
use tauri_specta::Event as _;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::core::db::Db;
use crate::core::error::AppResult;
use crate::core::time::now_rfc3339;


/// A guarded Write carries the whole file in its hook input.
const MAX_BODY: usize = 32 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct HooksInfo {
    pub port: u16,
    pub token: String,
}

impl HooksInfo {
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/hooks/{}", self.port, self.token)
    }
}

#[derive(Debug, PartialEq)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub body: String,
}

/// Parse a complete HTTP/1.1 request buffer. Returns None until the body is complete.
pub fn parse_request(buf: &[u8]) -> Option<Request> {
    let text = String::from_utf8_lossy(buf);
    let head_end = text.find("\r\n\r\n")?;
    let head = &text[..head_end];
    let mut lines = head.lines();
    let mut req = lines.next()?.split_whitespace();
    let method = req.next()?.to_string();
    let path = req.next()?.to_string();
    let len: usize = lines
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse().ok())
        .unwrap_or(0);
    let body_start = head_end + 4;
    if buf.len() < body_start + len {
        return None;
    }
    let body = String::from_utf8_lossy(&buf[body_start..body_start + len]).to_string();
    Some(Request { method, path, body })
}

#[derive(Debug, Clone, PartialEq)]
pub struct HookPayload {
    pub event: String,
    pub session_id: String,
    pub cwd: Option<String>,
    pub message: Option<String>,
    pub tool_name: Option<String>,
    pub reason: Option<String>,
}

/// Extract the fields Dossier keeps from a hook payload; unknown fields are ignored.
pub fn parse_hook(v: &Value) -> Option<HookPayload> {
    let event = v["hook_event_name"].as_str()?.to_string();
    let session_id = v["session_id"].as_str()?.to_string();
    if session_id.is_empty() {
        return None;
    }
    let message = v["last_assistant_message"]
        .as_str()
        .or_else(|| v["message"].as_str())
        .or_else(|| v["notification"].as_str())
        .map(|s| s.chars().take(2000).collect());
    Some(HookPayload {
        event,
        session_id,
        cwd: v["cwd"].as_str().map(str::to_string),
        message,
        tool_name: v["tool_name"].as_str().map(str::to_string),
        reason: v["reason"].as_str().map(str::to_string),
    })
}

/// State the session lands in after this hook.
pub fn state_for(p: &HookPayload) -> &'static str {
    match p.event.as_str() {
        "SessionEnd" => "ended",
        "PermissionRequest" => "needs_you",
        "Stop" => "idle",
        "Notification" => "notified",
        _ => "active",
    }
}

/// Dossier's own headless `claude -p` calls (`core::llm`) also fire the
/// owner's hooks; they run outside every repository in `/` or the internal folder.
pub fn is_internal(p: &HookPayload, repo_id: Option<i64>) -> bool {
    repo_id.is_none() && p.cwd.as_deref().is_some_and(crate::core::llm::is_internal_cwd)
}

/// Record a hook. Returns false when it was Dossier's own call and was ignored.
pub fn ingest_sync(c: &rusqlite::Connection, p: &HookPayload) -> AppResult<bool> {
    let repo_id: Option<i64> = match &p.cwd {
        Some(cwd) => c
            .query_row(
                "SELECT id FROM agents_repos WHERE ?1 = path OR ?1 LIKE path || '/%' ORDER BY LENGTH(path) DESC LIMIT 1",
                [cwd],
                |r| r.get(0),
            )
            .optional()?,
        None => None,
    };
    if is_internal(p, repo_id) {
        return Ok(false);
    }
    let last = match p.event.as_str() {
        "PermissionRequest" => p.tool_name.as_ref().map(|t| format!("wants to use {t}")),
        _ => p.message.clone(),
    };
    c.execute(
        "INSERT INTO agents_remote_sessions(source, session_id, repo_id, cwd, state, last_message, updated_at)
         VALUES ('hook', ?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(source, session_id) DO UPDATE SET repo_id = COALESCE(excluded.repo_id, repo_id),
           cwd = COALESCE(excluded.cwd, cwd), state = excluded.state,
           last_message = COALESCE(excluded.last_message, last_message), updated_at = excluded.updated_at",
        params![p.session_id, repo_id, p.cwd, state_for(p), last, now_rfc3339()],
    )?;
    Ok(true)
}

async fn branch_for(cwd: &str) -> Option<String> {
    super::git::git(Path::new(cwd), &["rev-parse", "--abbrev-ref", "HEAD"]).await.ok().filter(|b| !b.is_empty())
}

async fn handle(app: &AppHandle, db: &Db, token: &str, req: Request) -> (u16, String) {
    if let Some(run_token) = req.path.strip_prefix("/guard/").filter(|_| req.method == "POST") {
        return (200, super::path_hook::handle(app, run_token.to_string(), req.body).await);
    }
    if let Some(run_token) = mcp_token(&req.path) {
        return super::help::mcp_http::handle(app, db, run_token, &req.method, &req.body).await;
    }
    let (status, body) = handle_hook(app, db, token, req).await;
    (status, body.to_string())
}

async fn handle_hook(app: &AppHandle, db: &Db, token: &str, req: Request) -> (u16, &'static str) {
    if req.method != "POST" || req.path != format!("/hooks/{token}") {
        return (404, "{\"error\":\"not found\"}");
    }
    let v: Value = match serde_json::from_str(&req.body) {
        Ok(v) => v,
        Err(_) => return (400, "{\"error\":\"bad json\"}"),
    };
    let Some(p) = parse_hook(&v) else { return (400, "{\"error\":\"missing fields\"}") };
    let branch = match &p.cwd {
        Some(c) => branch_for(c).await,
        None => None,
    };
    let p2 = p.clone();
    let res = db
        .call(move |c| {
            if !ingest_sync(c, &p2)? {
                return Ok(false);
            }
            if let Some(b) = branch {
                c.execute("UPDATE agents_remote_sessions SET branch = ?2 WHERE source = 'hook' AND session_id = ?1", params![p2.session_id, b])?;
            }
            Ok(true)
        })
        .await;
    match res {
        Ok(false) => (200, "{}"),
        Ok(true) => {
            let _ = super::remote::RemoteUpdated(p.session_id.clone()).emit(app);
            if p.event == "PermissionRequest" {
                crate::core::notify::notify(app, crate::core::quiet::NotifyKind::AgentNeedsYou, "claude.ai session needs you", p.tool_name.as_deref().unwrap_or("permission requested"));
            }
            (200, "{}")
        }
        Err(e) => {
            log::warn!("hook ingest failed: {e}");
            (500, "{\"error\":\"db\"}")
        }
    }
}

/// The run token of an `/mcp/<token>` path (a query string is ignored).
pub fn mcp_token(path: &str) -> Option<&str> {
    let rest = path.strip_prefix("/mcp/")?;
    let token = rest.split('?').next().unwrap_or("");
    let ok = !token.is_empty() && token.len() <= 64 && token.chars().all(|c| c.is_ascii_alphanumeric());
    ok.then_some(token)
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Error",
    }
}

/// Bytes needed for the whole request once the head is in `buf`.
fn wanted_len(buf: &[u8]) -> Option<usize> {
    let head_end = buf.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&buf[..head_end]);
    let len: usize = head
        .lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse().ok())
        .unwrap_or(0);
    Some(head_end + 4 + len)
}

/// Read one request; the head is parsed once so large bodies stay linear.
async fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut buf = Vec::with_capacity(16 * 1024);
    let mut chunk = vec![0u8; 64 * 1024];
    let mut wanted: Option<usize> = None;
    loop {
        let n = match tokio::time::timeout(std::time::Duration::from_secs(5), stream.read(&mut chunk)).await {
            Ok(Ok(n)) if n > 0 => n,
            _ => return None,
        };
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() > MAX_BODY {
            return None;
        }
        if wanted.is_none() {
            wanted = wanted_len(&buf);
        }
        if wanted.is_some_and(|w| buf.len() >= w) {
            return parse_request(&buf);
        }
    }
}

async fn serve(app: AppHandle, db: Db, token: String, mut stream: TcpStream) {
    let (status, body) = match read_request(&mut stream).await {
        Some(r) => handle(&app, &db, &token, r).await,
        None => (400, "{\"error\":\"bad request\"}".to_string()),
    };
    let reason = reason_phrase(status);
    let allow = if status == 405 { "Allow: POST\r\n" } else { "" };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\n{allow}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.shutdown().await;
}

/// Bind the listener (reusing the saved port when possible) and serve forever.
pub async fn start(app: AppHandle, db: Db) -> AppResult<HooksInfo> {
    let (saved_port, saved_token) = db
        .call(|c| {
            Ok((
                crate::core::settings::value(c, "agents.hooks.port").and_then(|v| v.as_u64()).map(|p| p as u16),
                crate::core::settings::value(c, "agents.hooks.token").and_then(|v| v.as_str().map(str::to_string)),
            ))
        })
        .await?;
    let token = saved_token.unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string());
    let listener = match saved_port {
        Some(p) => match TcpListener::bind(("127.0.0.1", p)).await {
            Ok(l) => l,
            Err(_) => TcpListener::bind(("127.0.0.1", 0)).await?,
        },
        None => TcpListener::bind(("127.0.0.1", 0)).await?,
    };
    let port = listener.local_addr()?.port();
    let (t2, p2) = (token.clone(), port);
    db.call(move |c| {
        crate::core::settings::put(c, "agents.hooks.port", &serde_json::json!(p2))?;
        crate::core::settings::put(c, "agents.hooks.token", &serde_json::json!(t2))?;
        Ok(())
    })
    .await?;
    let info = HooksInfo { port, token: token.clone() };
    tauri::async_runtime::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((stream, addr)) => {
                    if !addr.ip().is_loopback() {
                        continue;
                    }
                    tauri::async_runtime::spawn(serve(app.clone(), db.clone(), token.clone(), stream));
                }
                Err(e) => {
                    log::warn!("hooks listener accept failed: {e}");
                    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                }
            }
        }
    });
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_parsing_waits_for_body() {
        let partial = b"POST /hooks/abc HTTP/1.1\r\nContent-Length: 10\r\n\r\n{\"a\":";
        assert!(parse_request(partial).is_none());
        let full = b"POST /hooks/abc HTTP/1.1\r\nHost: x\r\ncontent-length: 7\r\n\r\n{\"a\":1}";
        let r = parse_request(full).unwrap();
        assert_eq!(r, Request { method: "POST".into(), path: "/hooks/abc".into(), body: "{\"a\":1}".into() });
    }

    #[test]
    fn mcp_paths_carry_the_run_token() {
        assert_eq!(mcp_token("/mcp/abc123"), Some("abc123"));
        assert_eq!(mcp_token("/mcp/abc123?x=1"), Some("abc123"));
        assert_eq!(mcp_token("/mcp/"), None);
        assert_eq!(mcp_token("/mcp/../hooks"), None);
        assert_eq!(mcp_token("/guard/abc"), None);
        assert_eq!(reason_phrase(202), "Accepted");
        let get = b"GET /mcp/abc HTTP/1.1\r\nAccept: application/json, text/event-stream\r\n\r\n";
        assert_eq!(parse_request(get).unwrap().method, "GET");
        let post = b"POST /mcp/abc HTTP/1.1\r\nAccept: application/json, text/event-stream\r\nMcp-Session-Id: s1\r\nMCP-Protocol-Version: 2025-06-18\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}";
        assert_eq!(parse_request(post).unwrap().body, "{}");
    }

    #[test]
    fn wanted_len_counts_head_and_body() {
        assert_eq!(wanted_len(b"POST / HTTP/1.1\r\nContent-Length: 7\r\n\r\n{"), Some(45));
        assert_eq!(wanted_len(b"POST / HTTP/1.1\r\nContent-Length: 7\r\n"), None);
        assert_eq!(wanted_len(b"POST / HTTP/1.1\r\n\r\n"), Some(19));
    }

    #[test]
    fn hook_payload_fields() {
        let v: Value = serde_json::from_str(r#"{"hook_event_name":"Stop","session_id":"s1","cwd":"/Users/x/habits","last_assistant_message":"done","extra":1}"#).unwrap();
        let p = parse_hook(&v).unwrap();
        assert_eq!(p.event, "Stop");
        assert_eq!(p.message.as_deref(), Some("done"));
        assert_eq!(state_for(&p), "idle");
        let perm: Value = serde_json::from_str(r#"{"hook_event_name":"PermissionRequest","session_id":"s1","tool_name":"Bash"}"#).unwrap();
        assert_eq!(state_for(&parse_hook(&perm).unwrap()), "needs_you");
        assert!(parse_hook(&serde_json::json!({"hook_event_name":"Stop"})).is_none());
    }

    #[test]
    fn ingest_matches_repo_by_cwd_prefix() {
        let db = crate::modules::test_db();
        db.with(|c| {
            c.execute("INSERT INTO agents_repos(name, path) VALUES ('habits', '/Users/x/habits')", [])?;
            let p = HookPayload { event: "Stop".into(), session_id: "s1".into(), cwd: Some("/Users/x/habits/.claude/worktrees/a".into()), message: Some("hi".into()), tool_name: None, reason: None };
            ingest_sync(c, &p)?;
            ingest_sync(c, &HookPayload { event: "SessionEnd".into(), message: None, ..p.clone() })?;
            let (repo_id, state, last): (Option<i64>, String, Option<String>) =
                c.query_row("SELECT repo_id, state, last_message FROM agents_remote_sessions WHERE session_id = 's1'", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            assert_eq!(repo_id, Some(1));
            assert_eq!(state, "ended");
            assert_eq!(last.as_deref(), Some("hi"));
            // Dossier's own briefing calls are not sessions.
            for cwd in ["/", "/private/var/folders/ab/T/dossier-llm"] {
                let internal = HookPayload { session_id: format!("x{cwd}"), cwd: Some(cwd.into()), ..p.clone() };
                assert!(!ingest_sync(c, &internal)?);
            }
            let n: i64 = c.query_row("SELECT COUNT(*) FROM agents_remote_sessions", [], |r| r.get(0))?;
            assert_eq!(n, 1);
            Ok(())
        })
        .unwrap();
    }
}
