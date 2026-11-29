//! Reads, waits and argument handling run against a real `test_db`; starts
//! and sends go through a recording `Ops` that applies the same prompt
//! check, since the app's `start_thread` needs an `AppHandle`.

use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{json, Value};

use super::*;
use crate::modules::agents::testkit;

const T1: &str = "aaaa1111-0000-4000-8000-000000000001";
const T2: &str = "bbbb2222-0000-4000-8000-000000000002";

struct FakeOps {
    db: Db,
    starts: Mutex<Vec<String>>,
    sends: Mutex<Vec<(String, String)>>,
    stop: AtomicBool,
    n: AtomicUsize,
}

impl FakeOps {
    fn new() -> Self {
        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo(c, "alpha", None)?;
            testkit::repo(c, "beta", None)?;
            testkit::Thread { id: T1, repo_id: 1, title: "Fix the login bug", state: "done", ..Default::default() }.insert(c)?;
            testkit::Thread { id: T2, repo_id: 2, title: "Write docs", state: "working", ..Default::default() }.insert(c)?;
            c.execute("INSERT INTO agents_runs(thread_id, prompt, state, result_text) VALUES (?1, 'fix it', 'done', 'Fixed: the cookie expired.')", [T1])?;
            c.execute("INSERT INTO agents_runs(thread_id, prompt, state) VALUES (?1, 'docs', 'working')", [T2])?;
            Ok(())
        })
        .unwrap();
        FakeOps { db, starts: Mutex::new(Vec::new()), sends: Mutex::new(Vec::new()), stop: AtomicBool::new(false), n: AtomicUsize::new(0) }
    }
}

impl Ops for FakeOps {
    fn db(&self) -> &Db {
        &self.db
    }

    fn start(&self, input: StartInput) -> impl Future<Output = AppResult<Thread>> + Send {
        self.starts.lock().unwrap().push(format!(
            "{}|{}|{}|{:?}|{:?}|{}",
            input.repo_id,
            input.model.as_str(),
            input.permission_mode,
            input.effort,
            input.base_ref,
            input.prompt
        ));
        let n = self.n.fetch_add(1, Ordering::Relaxed);
        let db = self.db.clone();
        async move {
            threads::check_prompt(&input.prompt)?;
            let id = format!("cccc{n:04}-0000-4000-8000-000000000003");
            db.call(move |c| {
                testkit::Thread { id: &id, repo_id: input.repo_id, title: "New", state: "queued", ..Default::default() }.insert(c)?;
                store::get_thread(c, &id)
            })
            .await
        }
    }

    fn send(&self, thread_id: String, message: String) -> impl Future<Output = AppResult<Thread>> + Send {
        self.sends.lock().unwrap().push((thread_id.clone(), message.clone()));
        let db = self.db.clone();
        async move {
            threads::check_prompt(&message)?;
            db.call(move |c| store::get_thread(c, &thread_id)).await
        }
    }

    fn stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

fn req(method: &str, target: &str, body: &str, text: bool) -> Request {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut headers = vec![("host".to_string(), "127.0.0.1:1".to_string())];
    if text {
        headers.push(("accept".into(), "text/plain".into()));
    }
    Request { method: method.into(), path: path.into(), query: query.into(), headers, body: body.into() }
}

async fn call(ops: &FakeOps, method: &str, target: &str, body: &str) -> (u16, Value) {
    let r = handle(ops, &req(method, target, body, false)).await;
    let v = if r.body.is_empty() { Value::Null } else { serde_json::from_str(&r.body).unwrap() };
    (r.status, v)
}

async fn call_text(ops: &FakeOps, method: &str, target: &str, body: &str) -> (u16, String) {
    let r = handle(ops, &req(method, target, body, true)).await;
    (r.status, r.body)
}

#[tokio::test]
async fn repos_lists_every_repository() {
    let ops = FakeOps::new();
    let (s, v) = call(&ops, "GET", "/v1/repos", "").await;
    assert_eq!(s, 200);
    let names: Vec<&str> = v.as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["alpha", "beta"]);
    let (_, t) = call_text(&ops, "GET", "/v1/repos", "").await;
    assert_eq!(t, "alpha\tmain\tenabled\nbeta\tmain\tenabled\n");
}

#[tokio::test]
async fn threads_lists_through_the_sidebar_query() {
    let ops = FakeOps::new();
    let (s, v) = call(&ops, "GET", "/v1/threads", "").await;
    assert_eq!(s, 200);
    let rows = v.as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let t1 = rows.iter().find(|r| r["id"] == T1).unwrap();
    assert_eq!(t1["title"], "Fix the login bug");
    assert_eq!(t1["state"], "done");
    assert_eq!(t1["repo"], "alpha");
    let (_, v) = call(&ops, "GET", "/v1/threads?repo=beta", "").await;
    assert_eq!(v.as_array().unwrap().len(), 1);
    let (_, t) = call_text(&ops, "GET", "/v1/threads?repo=alpha", "").await;
    assert_eq!(t, format!("{T1}\tdone\talpha\tFix the login bug\n"));
}

#[tokio::test]
async fn status_carries_the_latest_result() {
    let ops = FakeOps::new();
    let (s, v) = call(&ops, "GET", &format!("/v1/threads/{T1}"), "").await;
    assert_eq!(s, 200);
    assert_eq!(v["run"]["resultText"], "Fixed: the cookie expired.");
    assert_eq!(v["lastResult"], "Fixed: the cookie expired.");
    assert_eq!(v["needsYou"], false);
    // A unique prefix is enough.
    let (_, t) = call_text(&ops, "GET", "/v1/threads/aaaa", "").await;
    assert!(t.contains("state: done\n"), "{t}");
    assert!(t.ends_with("\nFixed: the cookie expired.\n"), "{t}");
    assert_eq!(call(&ops, "GET", "/v1/threads/dddd", "").await.0, 404);
    assert_eq!(call(&ops, "GET", "/v1/threads/a", "").await.0, 400);
    assert_eq!(call(&ops, "GET", "/v1/threads/zzzz", "").await.0, 400);
}

#[tokio::test]
async fn start_resolves_the_repo_and_applies_defaults() {
    let ops = FakeOps::new();
    let (s, v) = call(&ops, "POST", "/v1/threads", r#"{"repo":"alpha","prompt":"Add a test"}"#).await;
    assert_eq!(s, 201, "{v}");
    assert_eq!(v["state"], "queued");
    assert_eq!(v["repo"], "alpha");
    ops.db.with(|c| crate::core::settings::put(c, repos::DEFAULT_PERMISSION_MODE_KEY, &json!("plan"))).unwrap();
    let body = r#"{"repo":"beta","prompt":"x","model":"fable","effort":"high","base":"dev"}"#;
    let (_, t) = call_text(&ops, "POST", "/v1/threads", body).await;
    assert_eq!(t, "cccc0001-0000-4000-8000-000000000003\n");
    let starts = ops.starts.lock().unwrap().clone();
    assert_eq!(starts[0], "1|auto|auto|None|None|Add a test");
    assert_eq!(starts[1], "2|fable|plan|Some(\"high\")|Some(\"dev\")|x");
}

#[tokio::test]
async fn start_refuses_bad_arguments() {
    let ops = FakeOps::new();
    let (s, v) = call(&ops, "POST", "/v1/threads", r#"{"repo":"gamma","prompt":"x"}"#).await;
    assert_eq!(s, 400);
    let msg = v["error"]["message"].as_str().unwrap();
    assert!(msg.contains("alpha") && msg.contains("beta"), "{msg}");
    assert_eq!(call(&ops, "POST", "/v1/threads", r#"{"repo":"alpha","prompt":"x","model":"gpt"}"#).await.0, 400);
    assert_eq!(call(&ops, "POST", "/v1/threads", r#"{"repo":"alpha","prompt":"x","worktreePath":"/"}"#).await.0, 400);
    assert_eq!(call(&ops, "POST", "/v1/threads", "not json").await.0, 400);
    // The shared prompt check still runs.
    let (s, v) = call(&ops, "POST", "/v1/threads", r#"{"repo":"alpha","prompt":"   "}"#).await;
    assert_eq!(s, 400);
    assert_eq!(v["error"]["code"], "invalid");
    assert_eq!(ops.starts.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn send_resolves_the_thread() {
    let ops = FakeOps::new();
    let (s, v) = call(&ops, "POST", "/v1/threads/bbbb2222/messages", r#"{"message":"Also the README"}"#).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["id"], T2);
    assert_eq!(ops.sends.lock().unwrap()[0], (T2.to_string(), "Also the README".to_string()));
    assert_eq!(call(&ops, "POST", "/v1/threads/dddd/messages", r#"{"message":"x"}"#).await.0, 404);
    assert_eq!(call(&ops, "POST", &format!("/v1/threads/{T2}/messages"), r#"{"msg":"x"}"#).await.0, 400);
}

#[tokio::test]
async fn wait_returns_once_settled_or_times_out() {
    let ops = FakeOps::new();
    let v = wait(&ops, T1, Duration::from_secs(5), Duration::from_millis(10)).await.unwrap();
    assert_eq!(v["timedOut"], false);
    assert_eq!(v["state"], "done");
    let v = wait(&ops, T2, Duration::from_millis(60), Duration::from_millis(10)).await.unwrap();
    assert_eq!(v["timedOut"], true);
    assert_eq!(v["state"], "working");
    // Turning the API off ends a wait early.
    ops.stop.store(true, Ordering::Relaxed);
    let v = wait(&ops, T2, Duration::from_secs(30), Duration::from_millis(10)).await.unwrap();
    assert_eq!(v["timedOut"], true);
    let (_, t) = call_text(&ops, "GET", &format!("/v1/threads/{T1}/wait?timeout=1"), "").await;
    assert!(t.contains("timed out: no\n"), "{t}");
    assert_eq!(call(&ops, "GET", &format!("/v1/threads/{T1}/wait?timeout=soon"), "").await.0, 400);
    assert!(settled(ThreadState::NeedsYou) && settled(ThreadState::PausedLimit) && !settled(ThreadState::Queued));
}

#[tokio::test]
async fn unknown_routes_and_methods() {
    let ops = FakeOps::new();
    assert_eq!(call(&ops, "GET", "/v1/nope", "").await.0, 404);
    assert_eq!(call(&ops, "DELETE", "/v1/threads", "").await.0, 404);
    let r = handle(&ops, &req("GET", "/mcp", "", false)).await;
    assert_eq!(r.status, 405);
}

#[tokio::test]
async fn mcp_lists_the_tools_and_calls_through() {
    let ops = FakeOps::new();
    let (s, v) = call(&ops, "POST", "/mcp", r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#).await;
    assert_eq!(s, 200);
    let names: Vec<&str> = v["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, super::super::mcp::TOOLS);
    let (_, v) = call(&ops, "POST", "/mcp", r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"dossier_list_threads","arguments":{}}}"#).await;
    assert_eq!(v["result"]["isError"], false);
    let listed: Value = serde_json::from_str(v["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(listed["repos"], json!(["alpha", "beta"]));
    assert_eq!(listed["threads"].as_array().unwrap().len(), 2);
    let start = r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"dossier_start_thread","arguments":{"repo":"alpha","prompt":"Go"}}}"#;
    let (_, v) = call(&ops, "POST", "/mcp", start).await;
    assert_eq!(v["result"]["isError"], false, "{v}");
    assert_eq!(ops.starts.lock().unwrap().len(), 1);
    let bad = r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"dossier_status","arguments":{"thread":"dddd"}}}"#;
    let (_, v) = call(&ops, "POST", "/mcp", bad).await;
    assert_eq!(v["result"]["isError"], true);
    let (s, v) = call(&ops, "POST", "/mcp", r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).await;
    assert_eq!((s, v), (202, Value::Null));
    let (_, v) = call(&ops, "POST", "/mcp", r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#).await;
    assert_eq!(v["result"]["serverInfo"]["name"], "dossier");
}
