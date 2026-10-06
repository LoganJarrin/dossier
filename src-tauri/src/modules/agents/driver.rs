//! One `claude -p` process per run: spawn, feed stdin, parse stdout NDJSON,
//! answer permission prompts, stop gracefully, and finalise the run.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::AppHandle;
use tauri_specta::Event as _;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};

pub use super::driver_cli::{build_args, resolve_claude, RunFlags};
use super::driver_cli::HOOK_DISABLING_ENV;
use super::checkpoints::{self, Phase};
use super::driver_guard;
use super::event_cap;
use super::git;
use super::items;
use super::items_store::{self, AgentsItemChanged};
use super::guard;
use super::lifecycle;
use super::model::Thread;
use crate::core::notify::notify;
use super::path_guard::Roots;
use super::path_hook_check::GUARDED_TOOLS;
use crate::core::quiet::NotifyKind;
use super::state::RunState;
use super::store;
use super::stream::{self, Line, ResultInfo};
use super::usage::LimitInfo;

/// Set when the app is quitting: stopped runs are left for the next launch to resume.
pub static SHUTTING_DOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A user turn: its text and worktree-relative image attachments.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UserInput {
    pub text: String,
    pub images: Vec<String>,
}

impl UserInput {
    pub fn text(text: String) -> UserInput {
        UserInput { text, images: Vec::new() }
    }
}

pub enum DriverMsg {
    User(UserInput),
    Control(String),
    Stop,
    /// The path guard refused a tool call (event JSON for the timeline).
    Blocked(String),
}

pub struct DriverCtx {
    pub app: AppHandle,
    pub db: Db,
    pub run_id: i64,
    pub thread: Thread,
    pub prompt: String,
    /// CLI model id for this run (`claude-opus-5-5` / `claude-fable-5-1`).
    pub model: String,
    /// True when this run resumes after a pause (a usage limit or a restart).
    pub auto_resume: bool,
    /// First event seq to write (a resumed run appends after its old events).
    pub seq_start: i64,
    pub resume: bool,
    pub claude_path: PathBuf,
    pub max_budget: Option<f64>,
    pub system_prompt: String,
    /// Worktree (read + write), original checkout (read only), home.
    pub roots: Roots,
    /// This launch starts a new Claude session after `/clear`.
    pub new_session: bool,
    /// Worktree-relative images sent with the prompt as image blocks.
    pub images: Vec<String>,
    /// A fork's or side chat's first launch: the source session to copy.
    pub fork_from: Option<String>,
    /// Sent to the CLI before the prompt but not stored as the owner's
    /// message: the summary a fresh session gets after a rewind.
    pub preamble: Option<String>,
}

const STDERR_TAIL: usize = 4000;

fn spawn(ctx: &DriverCtx, settings: &str, mcp_config: &str, env: &[(String, String)]) -> AppResult<Child> {
    let flags = RunFlags {
        model: &ctx.model,
        resume: ctx.resume,
        max_budget: ctx.max_budget,
        system_prompt: &ctx.system_prompt,
        settings,
        mcp_config,
        fork_from: ctx.fork_from.as_deref(),
    };
    let mut cmd = Command::new(&ctx.claude_path);
    cmd.args(build_args(&ctx.thread, &flags))
        .current_dir(&ctx.thread.worktree_path)
        .env("PATH", crate::core::proc::augmented_path())
        .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .env_remove("CLAUDECODE");
    for var in HOOK_DISABLING_ENV {
        cmd.env_remove(var);
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| AppError::External(format!("could not start claude: {e}")))
}

/// False when stdin is already closed or the write failed.
pub(super) async fn write_line(stdin: &mut Option<ChildStdin>, line: &str) -> bool {
    let Some(s) = stdin else { return false };
    if s.write_all(line.as_bytes()).await.is_err() || s.write_all(b"\n").await.is_err() {
        log::warn!("agent stdin closed");
        return false;
    }
    s.flush().await.is_ok()
}

fn signal(pid: u32, sig: &str) {
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("kill").arg(format!("-{sig}")).arg(pid.to_string()).status();
    }
    #[cfg(not(unix))]
    {
        let _ = (pid, sig);
    }
}

pub(super) struct Session {
    seq: i64,
    outcome: Option<ResultInfo>,
    stopping: bool,
    /// Limit info from an assistant message that wrapped a usage-limit error.
    limit: Option<LimitInfo>,
    /// The path guard's token for this process (see `path_hook`).
    pub(super) guard_token: String,
    /// Guarded tool calls seen in assistant messages: tool_use id → tool name.
    pub(super) pending: HashMap<String, String>,
    /// Tool calls the path guard refused in this process.
    pub(super) blocked: u32,
    /// Set when a guarded tool ran without the guard: the run is stopped and fails.
    pub(super) tripped: Option<String>,
}

/// Interrupt, then SIGINT after 5 s and SIGKILL after 9 s.
async fn begin_stop(stdin: &mut Option<ChildStdin>, pid: u32) -> tokio::task::JoinHandle<()> {
    write_line(stdin, &stream::control_interrupt(&uuid::Uuid::new_v4().to_string())).await;
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(5)).await;
        signal(pid, "INT");
        tokio::time::sleep(Duration::from_secs(4)).await;
        signal(pid, "KILL");
    })
}

/// Run the whole lifecycle for one run. The supervisor has already moved the run
/// to `starting`; this returns once the process is gone and the DB is final.
pub async fn drive(ctx: DriverCtx, mut rx: UnboundedReceiver<DriverMsg>) {
    let run_id = ctx.run_id;
    // The lease keeps the guard's hook token valid until this function returns.
    let driver_guard::Prepared { lease, settings, mcp, env } = match driver_guard::setup(&ctx).await {
        Ok(v) => v,
        Err(e) => {
            let _ = lifecycle::transition(&ctx.app, &ctx.db, run_id, RunState::Failed, Some(e.to_string())).await;
            notify(&ctx.app, NotifyKind::AgentUpdate, "Agent not started", &e.to_string());
            queue_late(&ctx, &mut rx, Vec::new()).await;
            return;
        }
    };
    let worktree = Path::new(&ctx.thread.worktree_path);
    checkpoints::record(&ctx.db, run_id, worktree, Phase::Start).await;
    let mut child = match spawn(&ctx, &settings, &mcp, &env) {
        Ok(c) => c,
        Err(e) => {
            checkpoints::record(&ctx.db, run_id, worktree, Phase::End).await;
            let _ = lifecycle::transition(&ctx.app, &ctx.db, run_id, RunState::Failed, Some(e.to_string())).await;
            notify(&ctx.app, NotifyKind::AgentUpdate, "Agent failed to start", &e.to_string());
            queue_late(&ctx, &mut rx, Vec::new()).await;
            return;
        }
    };
    let pid = child.id().unwrap_or(0);
    let mut stdin = child.stdin.take();
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill().await;
        let _ = lifecycle::transition(&ctx.app, &ctx.db, run_id, RunState::Failed, Some("claude stdout was not captured".into())).await;
        queue_late(&ctx, &mut rx, Vec::new()).await;
        return;
    };
    let stderr_tail = Arc::new(Mutex::new(String::new()));
    if let Some(err) = child.stderr.take() {
        let tail = stderr_tail.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(err).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                if let Ok(mut t) = tail.lock() {
                    t.push_str(&l);
                    t.push('\n');
                    if t.len() > STDERR_TAIL * 2 {
                        let cut = t.len() - STDERR_TAIL;
                        let cut = (cut..t.len()).find(|i| t.is_char_boundary(*i)).unwrap_or(cut);
                        t.drain(..cut);
                    }
                }
            }
        });
    }
    let mut lines = BufReader::new(stdout).lines();
    let mut s = Session {
        seq: ctx.seq_start, outcome: None, stopping: false, limit: None,
        guard_token: lease.token.clone(), pending: HashMap::new(), blocked: 0, tripped: None,
    };

    if ctx.new_session {
        record_session_cleared(&ctx, &mut s).await;
    }
    let sent = match &ctx.preamble {
        Some(note) => super::rewind_note::prepend(note, &ctx.prompt),
        None => ctx.prompt.clone(),
    };
    write_line(&mut stdin, &user_line(&ctx, &sent, &ctx.images)).await;
    let input_kind = if ctx.auto_resume { "auto_resume" } else { "prompt" };
    let input_json = serde_json::json!({ "text": ctx.prompt, "model": ctx.model, "images": ctx.images }).to_string();
    record(&ctx, &mut s, "user_input", Some(input_kind), &input_json).await;
    let _ = lifecycle::transition(&ctx.app, &ctx.db, run_id, RunState::Working, None).await;
    let mut killer: Option<tokio::task::JoinHandle<()>> = None;
    // Follow-ups that arrived once the process stopped taking input; queued as a new run.
    let mut late: Vec<UserInput> = Vec::new();

    loop {
        tokio::select! {
            line = lines.next_line() => match line {
                Ok(Some(l)) => {
                    let finished = handle_line(&ctx, &mut s, &mut stdin, &l).await;
                    if finished {
                        stdin.take();
                    }
                    if s.tripped.is_some() && !s.stopping {
                        s.stopping = true;
                        killer = Some(begin_stop(&mut stdin, pid).await);
                    }
                }
                _ => break,
            },
            msg = rx.recv() => match msg {
                Some(DriverMsg::User(input)) => {
                    if !s.stopping && write_line(&mut stdin, &user_line(&ctx, &input.text, &input.images)).await {
                        record(&ctx, &mut s, "user_input", Some("follow_up"), &serde_json::json!({ "text": input.text, "images": input.images }).to_string()).await;
                    } else {
                        late.push(input);
                    }
                }
                Some(DriverMsg::Control(json)) => {
                    write_line(&mut stdin, &json).await;
                }
                Some(DriverMsg::Blocked(json)) => {
                    s.blocked += 1;
                    record(&ctx, &mut s, "guard", Some("blocked"), &json).await;
                }
                Some(DriverMsg::Stop) | None => {
                    if !s.stopping {
                        s.stopping = true;
                        killer = Some(begin_stop(&mut stdin, pid).await);
                    }
                }
            },
        }
    }
    stdin.take();
    let status = match tokio::time::timeout(Duration::from_secs(10), child.wait()).await {
        Ok(Ok(st)) => st.code().map(i64::from),
        _ => {
            let _ = child.kill().await;
            None
        }
    };
    if let Some(k) = killer {
        k.abort();
    }
    finalise(&ctx, s, status, stderr_tail).await;
    queue_late(&ctx, &mut rx, late).await;
    drop(lease);
}

/// Close the channel (later sends fail, so `send_follow_up` queues them itself)
/// and queue follow-ups the process never read, plus the composer's held
/// messages once the run finished well, as one new run on the thread.
async fn queue_late(ctx: &DriverCtx, rx: &mut UnboundedReceiver<DriverMsg>, mut late: Vec<UserInput>) {
    rx.close();
    while let Ok(msg) = rx.try_recv() {
        if let DriverMsg::User(input) = msg {
            late.push(input);
        }
    }
    let (db, run_id) = (ctx.db.clone(), ctx.run_id);
    // Held messages wait out a failed, stopped or paused run; the owner can still send them now.
    let done = db.call(move |c| Ok(store::get_run(c, run_id)?.state == RunState::Done)).await.unwrap_or(false);
    if late.is_empty() && !done {
        return;
    }
    // The supervisor starts it on the `Finished` message sent once this returns.
    if let Err(e) = super::composer::queue::flush(&ctx.app, &ctx.db, &ctx.thread.id, late, done).await {
        log::warn!("agents: queueing follow-ups after run {} failed: {e}", ctx.run_id);
        notify(&ctx.app, NotifyKind::AgentUpdate, &format!("Follow-up not sent · {}", ctx.thread.title), &e.to_string());
    }
}

/// The stdin line for a user turn: plain text, or content blocks when it
/// carries images (unreadable ones are skipped and logged).
fn user_line(ctx: &DriverCtx, text: &str, images: &[String]) -> String {
    if images.is_empty() {
        return stream::user_message(text);
    }
    let blocks = super::composer::attachments::image_blocks(Path::new(&ctx.thread.worktree_path), images);
    stream::user_message_with_images(text, blocks)
}

pub(super) async fn record(ctx: &DriverCtx, s: &mut Session, kind: &str, subtype: Option<&str>, json: &str) {
    let changes = items::fold_raw(s.seq, kind, subtype, json);
    record_changes(ctx, s, kind, subtype, json, changes).await;
}

/// The `/clear` divider: a `dossier`/`session_cleared` event row with a
/// system note item at its seq. The item id and ordinal follow `items`'
/// scheme for block 0 of a line (`<seq>.0`, seq × 1000); `items::fold_raw`
/// ignores this kind, so a re-fold from events drops the note.
async fn record_session_cleared(ctx: &DriverCtx, s: &mut Session) {
    let seq = s.seq;
    let note = items::ItemChange::Upsert(items::NewItem {
        item_id: format!("{seq}.0"),
        ordinal: seq * 1000,
        kind: items::ItemKind::SystemNote,
        status: "session_cleared".into(),
        text: Some("New session · Claude starts without the earlier conversation".into()),
        tool_name: None,
        input_json: None,
        is_error: false,
        parent_tool_use_id: None,
    });
    let json = serde_json::json!({ "note": "session_cleared", "session_id": ctx.thread.session_id }).to_string();
    record_changes(ctx, s, "dossier", Some("session_cleared"), &json, vec![note]).await;
}

async fn record_changes(ctx: &DriverCtx, s: &mut Session, kind: &str, subtype: Option<&str>, json: &str, changes: Vec<items::ItemChange>) {
    let seq = s.seq;
    s.seq += 1;
    // Stored capped; callers keep the full line for their own checks.
    let j = event_cap::cap_line(kind, subtype, json).into_owned();
    let (db, run_id, k, st) = (ctx.db.clone(), ctx.run_id, kind.to_string(), subtype.map(str::to_string));
    let changed = match db.call(move |c| items_store::record_line(c, run_id, seq, &k, st.as_deref(), &j, &changes)).await {
        Ok(v) => v,
        Err(e) => {
            log::warn!("event insert failed: {e}");
            Vec::new()
        }
    };
    for item in changed {
        let _ = AgentsItemChanged { thread_id: ctx.thread.id.clone(), run_id, item }.emit(&ctx.app);
    }
}

/// Returns true once the `result` line arrived (the process should wind down).
async fn handle_line(ctx: &DriverCtx, s: &mut Session, stdin: &mut Option<ChildStdin>, raw: &str) -> bool {
    let Some(p) = stream::parse_line(raw) else { return false };
    record(ctx, s, &p.kind, p.subtype.as_deref(), raw).await;
    match p.line {
        Line::Init { session_id, .. } if !session_id.is_empty() => {
            let (db, tid) = (ctx.db.clone(), ctx.thread.id.clone());
            let _ = db.call(move |c| store::set_session_id(c, &tid, &session_id)).await;
            false
        }
        Line::ControlRequest(req) if req.subtype == "can_use_tool" => {
            driver_guard::handle_permission(ctx, s, stdin, req).await;
            false
        }
        Line::ControlRequest(req) => {
            let resp = serde_json::json!({
                "type": "control_response",
                "response": { "subtype": "error", "request_id": req.request_id, "error": format!("Dossier does not handle {}", req.subtype) }
            });
            write_line(stdin, &resp.to_string()).await;
            false
        }
        Line::Result(r) => {
            s.outcome = Some(r);
            true
        }
        Line::RateLimit(info) => {
            guard::observe(&ctx.app, &ctx.db, info, "event").await;
            false
        }
        Line::Assistant { tool_uses, limit, .. } => {
            for t in tool_uses.into_iter().filter(|t| GUARDED_TOOLS.contains(&t.name.as_str())) {
                s.pending.insert(t.id, t.name);
            }
            if let Some(info) = limit {
                s.limit = Some(info.clone());
                guard::observe(&ctx.app, &ctx.db, info, "assistant").await;
            }
            false
        }
        Line::User { .. } => {
            driver_guard::tripwire(ctx, s, raw).await;
            false
        }
        _ => false,
    }
}

async fn finalise(ctx: &DriverCtx, s: Session, exit_code: Option<i64>, stderr_tail: Arc<Mutex<String>>) {
    let run_id = ctx.run_id;
    let tail = stderr_tail.lock().map(|t| crate::core::text::tail(&t, 1500)).unwrap_or_default();
    let summary = git::summarise(Path::new(&ctx.thread.worktree_path), &ctx.thread.base_ref, run_id).await;
    checkpoints::record(&ctx.db, run_id, Path::new(&ctx.thread.worktree_path), Phase::End).await;
    let (db, sum) = (ctx.db.clone(), summary.clone());
    let _ = db.call(move |c| store::save_summary(c, &sum)).await;

    if s.stopping && s.outcome.is_none() && SHUTTING_DOWN.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let (next, error) = match (&s.outcome, s.stopping) {
        _ if s.tripped.is_some() => {
            if let Some(r) = s.outcome.clone() {
                let _ = ctx.db.call(move |c| store::record_result(c, run_id, &r, exit_code)).await;
            }
            (RunState::Failed, s.tripped.clone())
        }
        (Some(r), _) if r.is_usage_limit() && !s.stopping => {
            let (db, r2) = (ctx.db.clone(), r.clone());
            let _ = db.call(move |c| store::record_result(c, run_id, &r2, exit_code)).await;
            let (db, tail2) = (ctx.db.clone(), tail.clone());
            let _ = db.call(move |c| store::set_exit(c, run_id, exit_code, if tail2.is_empty() { None } else { Some(&tail2) })).await;
            pause_for_limit(ctx, s.limit.clone()).await;
            return;
        }
        (Some(r), _) => {
            let (db, r2) = (ctx.db.clone(), r.clone());
            let _ = db.call(move |c| store::record_result(c, run_id, &r2, exit_code)).await;
            if r.is_error || r.subtype != "success" {
                // e.g. "Sandbox required but unavailable: …" when the OS sandbox cannot start.
                (RunState::Failed, (!r.errors.is_empty()).then(|| r.errors.join("; ")))
            } else {
                (RunState::Done, None)
            }
        }
        (None, true) => (RunState::Cancelled, Some("stopped by you".to_string())),
        (None, false) => {
            let msg = if tail.is_empty() {
                format!("claude exited with code {} before producing a result", exit_code.map(|c| c.to_string()).unwrap_or_else(|| "?".into()))
            } else {
                format!("claude exited with code {}: {tail}", exit_code.map(|c| c.to_string()).unwrap_or_else(|| "?".into()))
            };
            (RunState::Failed, Some(msg))
        }
    };
    let (db, tail2) = (ctx.db.clone(), tail.clone());
    let _ = db.call(move |c| store::set_exit(c, run_id, exit_code, if tail2.is_empty() { None } else { Some(&tail2) })).await;
    let _ = lifecycle::transition(&ctx.app, &ctx.db, run_id, next, error.clone()).await;
    if next == RunState::Done {
        super::thread_title::after_run(&ctx.app, &ctx.db, &ctx.thread.id, run_id);
    }
    let body = match next {
        RunState::Done => format!("{} files changed, {} commits{}", summary.files_changed, summary.commits.len(), blocked_note(s.blocked)),
        RunState::Failed => error.or_else(|| s.outcome.as_ref().map(|r| r.subtype.clone())).unwrap_or_default(),
        _ => String::new(),
    };
    let title = match next {
        RunState::Done => Some(format!("Done · {}", ctx.thread.title)),
        RunState::Failed => Some(format!("Failed · {}", ctx.thread.title)),
        _ => None,
    };
    if let Some(title) = title {
        super::settle::notify_thread(&ctx.app, &ctx.db, &ctx.thread.id, NotifyKind::AgentUpdate, &title, &body).await;
    }
}

/// ", 2 tool calls blocked" when the path guard refused anything in this process.
fn blocked_note(n: u32) -> String {
    match n {
        0 => String::new(),
        1 => ", 1 tool call blocked".into(),
        n => format!(", {n} tool calls blocked"),
    }
}

/// A usage limit ended the turn: pause (not fail) and tell the owner when it resumes.
async fn pause_for_limit(ctx: &DriverCtx, limit: Option<LimitInfo>) {
    match guard::pause(&ctx.app, &ctx.db, ctx.run_id, limit).await {
        Ok(when) => {
            let body = format!("Claude usage limit reached; resumes after {when}");
            super::settle::notify_thread(&ctx.app, &ctx.db, &ctx.thread.id, NotifyKind::AgentUpdate, &format!("Paused · {}", ctx.thread.title), &body).await
        }
        Err(e) => {
            log::warn!("agents: pausing run {} failed: {e}", ctx.run_id);
            let _ = lifecycle::transition(&ctx.app, &ctx.db, ctx.run_id, RunState::Failed, Some(format!("usage limit reached; could not pause: {e}"))).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::blocked_note;

    #[test]
    fn blocked_note_counts_refusals() {
        assert_eq!(blocked_note(0), "");
        assert_eq!(blocked_note(1), ", 1 tool call blocked");
        assert_eq!(blocked_note(3), ", 3 tool calls blocked");
    }
}
