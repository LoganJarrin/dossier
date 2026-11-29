//! What the control API can do, shared by the REST routes (`handle`) and the
//! MCP tools (`mcp`): list repositories and threads, read a thread's status,
//! start a thread, send a follow-up, and wait for a run to finish. Starting
//! and sending go through `Ops`, whose app implementation calls the same
//! `threads::start_thread` / `send_follow_up` the UI uses, so validation,
//! the usage guard and the concurrency cap all apply. There is no approve or
//! deny: permission prompts stay with the owner in Dossier.

use std::future::Future;
use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

use super::http::{Request, Response};
use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::modules::agents::model::{Run, Thread};
use crate::modules::agents::routing::ModelChoice;
use crate::modules::agents::state::{ThreadState, DEFAULT_PERMISSION_MODE, PERMISSION_MODES};
use crate::modules::agents::threads::{self, StartInput};
use crate::modules::agents::{queries, repos, store};

/// The longest a wait may hold a connection.
pub const MAX_WAIT: Duration = Duration::from_secs(600);
/// How often a wait rereads the thread.
pub const POLL: Duration = Duration::from_millis(500);

/// The writes the API makes, behind a seam so tests can stand in for the
/// app (the real ones need an `AppHandle` and the supervisor).
pub trait Ops: Send + Sync {
    fn db(&self) -> &Db;
    /// `threads::start_thread`.
    fn start(&self, input: StartInput) -> impl Future<Output = AppResult<Thread>> + Send;
    /// `threads::send_follow_up`.
    fn send(&self, thread_id: String, message: String) -> impl Future<Output = AppResult<Thread>> + Send;
    /// The API was turned off: waits return early.
    fn stopping(&self) -> bool;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartArgs {
    /// A repository name (or id).
    pub repo: Value,
    pub prompt: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub base: Option<String>,
}

pub fn parse_args<T: serde::de::DeserializeOwned>(v: &Value) -> AppResult<T> {
    serde_json::from_value(v.clone()).map_err(|e| AppError::invalid(format!("bad arguments: {e}")))
}

fn non_empty(v: Option<&str>) -> Option<&str> {
    v.map(str::trim).filter(|s| !s.is_empty())
}

pub fn thread_json(t: &Thread) -> Value {
    json!({
        "id": t.id,
        "title": t.title,
        "state": t.state.to_string(),
        "repo": t.repo_name,
        "branch": t.branch,
        "model": t.model.as_str(),
        "mode": t.permission_mode,
        "effort": t.effort,
        "archived": t.archived,
        "createdAt": t.created_at,
        "updatedAt": t.updated_at,
    })
}

fn run_json(r: &Run) -> Value {
    json!({
        "id": r.id,
        "state": r.state.as_str(),
        "startedAt": r.started_at,
        "endedAt": r.ended_at,
        "resultText": r.result_text,
        "error": r.error,
        "costUsd": r.cost_usd,
    })
}

pub fn repos_sync(c: &Connection) -> AppResult<Value> {
    let list = repos::list_sync(c)?;
    Ok(Value::Array(
        list.iter().map(|r| json!({ "id": r.id, "name": r.name, "path": r.path, "defaultBranch": r.default_branch, "enabled": r.enabled })).collect(),
    ))
}

/// Unarchived threads as the sidebar lists them, optionally one repository's.
pub fn threads_sync(c: &Connection, repo: Option<&str>) -> AppResult<Value> {
    let list = threads::list_threads(c, false)?;
    Ok(Value::Array(list.iter().filter(|t| repo.is_none_or(|r| t.repo_name == r)).map(thread_json).collect()))
}

/// A thread id, or a unique prefix of one (at least 4 characters). Side
/// chats are not addressable, as in the lists.
pub fn resolve_thread(c: &Connection, s: &str) -> AppResult<String> {
    let s = s.trim().to_ascii_lowercase();
    let ok = (4..=36).contains(&s.len()) && s.chars().all(|ch| ch.is_ascii_hexdigit() || ch == '-');
    if !ok {
        return Err(AppError::invalid("a thread id is its UUID or at least its first 4 characters"));
    }
    let mut st = c.prepare("SELECT id FROM agents_threads WHERE id LIKE ?1 || '%' AND side_of_thread_id IS NULL ORDER BY id LIMIT 2")?;
    let ids = st.query_map([&s], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    match ids.as_slice() {
        [one] => Ok(one.clone()),
        [] => Err(AppError::not_found("thread")),
        _ => Err(AppError::invalid("that id prefix matches several threads; use more of it")),
    }
}

/// A repository by name, or by id when no repository has that name.
pub fn resolve_repo(c: &Connection, v: &Value) -> AppResult<i64> {
    let name = match v {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => return Err(AppError::invalid("repo must be a repository name")),
    };
    if let Some(id) = c.query_row("SELECT id FROM agents_repos WHERE name = ?1", [&name], |r| r.get(0)).optional()? {
        return Ok(id);
    }
    if let Ok(id) = name.parse::<i64>() {
        if let Some(id) = c.query_row("SELECT id FROM agents_repos WHERE id = ?1", [id], |r| r.get(0)).optional()? {
            return Ok(id);
        }
    }
    let names: Vec<String> = repos::enabled_by_recent_use(c)?.into_iter().map(|(_, n)| n).collect();
    let shown: String = name.chars().take(60).collect();
    let known = if names.is_empty() { "none".to_string() } else { names.join(", ") };
    Err(AppError::invalid(format!("no repository named \"{shown}\"; enabled repositories: {known}")))
}

/// The permission mode the new-thread composer starts in.
pub fn default_mode(c: &Connection) -> String {
    crate::core::settings::value(c, repos::DEFAULT_PERMISSION_MODE_KEY)
        .and_then(|v| v.as_str().map(str::to_string))
        .filter(|m| PERMISSION_MODES.contains(&m.as_str()))
        .unwrap_or_else(|| DEFAULT_PERMISSION_MODE.to_string())
}

/// `StartArgs` → the UI's `StartInput`, with the composer's defaults for a
/// model or mode left out.
pub fn start_input(c: &Connection, a: StartArgs) -> AppResult<StartInput> {
    let repo_id = resolve_repo(c, &a.repo)?;
    let model = match non_empty(a.model.as_deref()) {
        Some(m) => m.parse::<ModelChoice>().map_err(|()| AppError::invalid("model must be auto, opus or fable"))?,
        None => repos::default_model(c, repo_id),
    };
    let permission_mode = non_empty(a.mode.as_deref()).map(str::to_string).unwrap_or_else(|| default_mode(c));
    Ok(StartInput {
        repo_id,
        prompt: a.prompt,
        model,
        permission_mode,
        worktree_path: None,
        title: None,
        effort: non_empty(a.effort.as_deref()).map(str::to_string),
        attachments: Vec::new(),
        base_ref: non_empty(a.base.as_deref()).map(str::to_string),
    })
}

pub async fn start<O: Ops>(ops: &O, args: &Value) -> AppResult<Value> {
    let a: StartArgs = parse_args(args)?;
    let input = ops.db().read(move |c| start_input(c, a)).await?;
    let t = ops.start(input).await?;
    Ok(thread_json(&t))
}

pub async fn send<O: Ops>(ops: &O, thread: &str, message: String) -> AppResult<Value> {
    let t = thread.to_string();
    let id = ops.db().read(move |c| resolve_thread(c, &t)).await?;
    let th = ops.send(id, message).await?;
    Ok(thread_json(&th))
}

/// The thread, its newest run (with its result text or error) and the
/// newest successful run's result.
pub fn status_sync(c: &Connection, thread_id: &str) -> AppResult<(ThreadState, Value)> {
    let t = store::get_thread(c, thread_id)?;
    let run = queries::latest_run(c, thread_id)?;
    let last_done = queries::last_done_run(c, thread_id)?;
    let mut v = thread_json(&t);
    v["run"] = run.as_ref().map(run_json).unwrap_or(Value::Null);
    v["lastResult"] = json!(last_done.and_then(|r| r.result_text));
    v["needsYou"] = json!(t.state == ThreadState::NeedsYou);
    Ok((t.state, v))
}

async fn read_status(db: &Db, thread: String) -> AppResult<(ThreadState, Value)> {
    db.read(move |c| {
        let id = resolve_thread(c, &thread)?;
        let tx = c.unchecked_transaction()?;
        status_sync(&tx, &id)
    })
    .await
}

pub async fn status<O: Ops>(ops: &O, thread: &str) -> AppResult<Value> {
    Ok(read_status(ops.db(), thread.to_string()).await?.1)
}

/// Nothing more will happen without someone acting: the run finished, or
/// it waits for the owner (a permission prompt) or a usage limit.
pub fn settled(s: ThreadState) -> bool {
    !matches!(s, ThreadState::Queued | ThreadState::Starting | ThreadState::Working)
}

/// Wait until the thread settles or `timeout` (at most `MAX_WAIT`) passes;
/// either way the answer is its status with `timedOut`.
pub async fn wait<O: Ops>(ops: &O, thread: &str, timeout: Duration, poll: Duration) -> AppResult<Value> {
    let t = thread.to_string();
    let id = ops.db().read(move |c| resolve_thread(c, &t)).await?;
    let deadline = Instant::now() + timeout.min(MAX_WAIT);
    loop {
        let (state, mut v) = read_status(ops.db(), id.clone()).await?;
        if settled(state) {
            v["timedOut"] = json!(false);
            return Ok(v);
        }
        let now = Instant::now();
        if now >= deadline || ops.stopping() {
            v["timedOut"] = json!(true);
            return Ok(v);
        }
        tokio::time::sleep(poll.min(deadline - now)).await;
    }
}

pub fn error_status(e: &AppError) -> u16 {
    match e {
        AppError::Invalid(_) => 400,
        AppError::NotFound(_) => 404,
        AppError::Conflict(_) => 409,
        _ => 500,
    }
}

// ---- REST ----

/// How a success renders for `Accept: text/plain` (the shell CLI).
enum Kind {
    Repos,
    Threads,
    /// Start or send: the thread id alone.
    Id,
    Status,
}

fn one_line(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

fn str_of<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

fn status_text(v: &Value) -> String {
    let mut out = format!(
        "id: {}\ntitle: {}\nrepo: {}\nbranch: {}\nstate: {}\n",
        str_of(v, "id"),
        one_line(str_of(v, "title")),
        str_of(v, "repo"),
        str_of(v, "branch"),
        str_of(v, "state")
    );
    if let Some(t) = v["timedOut"].as_bool() {
        out.push_str(if t { "timed out: yes\n" } else { "timed out: no\n" });
    }
    if v["needsYou"].as_bool() == Some(true) {
        out.push_str("note: waiting for you in Dossier (answer the prompt there)\n");
    }
    if let Some(e) = v["run"]["error"].as_str() {
        out.push_str(&format!("error: {}\n", one_line(e)));
    }
    if let Some(r) = v["run"]["resultText"].as_str() {
        out.push('\n');
        out.push_str(r);
        if !r.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

fn render_text(kind: Kind, v: &Value) -> String {
    let rows = || v.as_array().cloned().unwrap_or_default();
    match kind {
        Kind::Repos => rows()
            .iter()
            .map(|r| format!("{}\t{}\t{}\n", str_of(r, "name"), str_of(r, "defaultBranch"), if r["enabled"] == true { "enabled" } else { "disabled" }))
            .collect(),
        Kind::Threads => rows()
            .iter()
            .map(|t| format!("{}\t{}\t{}\t{}\n", str_of(t, "id"), str_of(t, "state"), str_of(t, "repo"), one_line(str_of(t, "title"))))
            .collect(),
        Kind::Id => format!("{}\n", str_of(v, "id")),
        Kind::Status => status_text(v),
    }
}

fn body_json(req: &Request) -> AppResult<Value> {
    serde_json::from_str(&req.body).map_err(|_| AppError::invalid("the request body must be JSON"))
}

fn wait_timeout(req: &Request) -> AppResult<Duration> {
    let secs = match req.param("timeout") {
        Some(s) => s.parse::<u64>().map_err(|_| AppError::invalid("timeout is a number of seconds (1–600)"))?,
        None => MAX_WAIT.as_secs(),
    };
    Ok(Duration::from_secs(secs.clamp(1, MAX_WAIT.as_secs())))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MessageBody {
    message: String,
}

fn not_found(text: bool) -> Response {
    if text { Response::text(404, "no such endpoint\n") } else { Response::error(404, "not_found", "no such endpoint") }
}

/// Route one authenticated request.
pub async fn handle<O: Ops>(ops: &O, req: &Request) -> Response {
    let text = req.wants_text();
    let segs: Vec<&str> = req.path.trim_end_matches('/').split('/').skip(1).collect();
    let (ok_status, kind, result) = match (req.method.as_str(), segs.as_slice()) {
        ("POST", ["mcp"]) => return super::mcp::handle(ops, &req.body).await,
        (_, ["mcp"]) => return Response::empty(405).with_header("Allow", "POST"),
        ("GET", ["v1", "repos"]) => (200, Kind::Repos, ops.db().read(repos_sync).await),
        ("GET", ["v1", "threads"]) => {
            let repo = req.param("repo").map(str::to_string);
            (200, Kind::Threads, ops.db().read(move |c| threads_sync(c, repo.as_deref())).await)
        }
        ("POST", ["v1", "threads"]) => {
            let r = match body_json(req) {
                Ok(b) => start(ops, &b).await,
                Err(e) => Err(e),
            };
            (201, Kind::Id, r)
        }
        ("GET", ["v1", "threads", id]) => (200, Kind::Status, status(ops, id).await),
        ("POST", ["v1", "threads", id, "messages"]) => {
            let r = match body_json(req).and_then(|b| parse_args::<MessageBody>(&b)) {
                Ok(b) => send(ops, id, b.message).await,
                Err(e) => Err(e),
            };
            (200, Kind::Id, r)
        }
        ("GET", ["v1", "threads", id, "wait"]) => {
            let r = match wait_timeout(req) {
                Ok(t) => wait(ops, id, t, POLL).await,
                Err(e) => Err(e),
            };
            (200, Kind::Status, r)
        }
        _ => return not_found(text),
    };
    match result {
        Ok(v) if text => Response::text(ok_status, render_text(kind, &v)),
        Ok(v) => Response::json(ok_status, &v),
        Err(e) => {
            let status = error_status(&e);
            if status == 500 {
                log::warn!("control API: {} {} failed: {e}", req.method, req.path);
            }
            if text {
                Response::text(status, format!("{e}\n"))
            } else {
                Response::error(status, e.code(), &e.to_string())
            }
        }
    }
}

#[cfg(test)]
#[path = "api_tests.rs"]
mod tests;
