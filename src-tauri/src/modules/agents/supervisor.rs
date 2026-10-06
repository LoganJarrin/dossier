//! Supervisor actor: FIFO queue, concurrency cap, memory hold, usage hold,
//! auto-resume of runs paused by a usage limit, and the live process table
//! used to talk to running agents.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::AppHandle;
use tokio::sync::mpsc::{self, UnboundedSender};

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};

use super::driver::{self, DriverCtx, DriverMsg};
use super::git::parse_swapusage;
use super::guard;
use super::lifecycle;
use super::path_guard::{self, Roots};
use super::repos::system_prompt_sync;
use super::routing;
use super::state::RunState;
use super::store;
use super::usage_store::{self, now_epoch};

pub const DEFAULT_MAX_CONCURRENT: i64 = 2;
/// Settings keys Settings → Agents writes directly.
pub const MAX_CONCURRENT_KEY: &str = "agents.maxConcurrent";
pub const MAX_BUDGET_KEY: &str = "agents.maxBudgetUsd";
pub const CLAUDE_PATH_KEY: &str = "agents.claudePath";
const SWAP_FREE_MIN: f64 = 0.15;
const HOLD_RETRY: Duration = Duration::from_secs(30);

pub enum SupMsg {
    Enqueue,
    Finished,
}

pub struct RunHandle {
    pub run_id: i64,
    pub tx: UnboundedSender<DriverMsg>,
}

#[derive(Clone)]
pub struct Supervisor {
    tx: UnboundedSender<SupMsg>,
    live: Arc<Mutex<HashMap<String, RunHandle>>>,
    held: Arc<AtomicBool>,
    held_usage: Arc<AtomicBool>,
}

/// The supervisor's inbox until `Supervisor::run` starts reading it.
pub struct Pending(mpsc::UnboundedReceiver<SupMsg>);

impl Supervisor {
    /// A supervisor that accepts messages now and starts runs once `run` is
    /// called (after the hooks server every run depends on is listening).
    pub fn new() -> (Supervisor, Pending) {
        let (tx, rx) = mpsc::unbounded_channel();
        let live = Arc::new(Mutex::new(HashMap::new()));
        let held = Arc::new(AtomicBool::new(false));
        let held_usage = Arc::new(AtomicBool::new(false));
        (Supervisor { tx, live, held, held_usage }, Pending(rx))
    }

    pub fn run(&self, app: AppHandle, db: Db, pending: Pending) {
        tauri::async_runtime::spawn(run_loop(app, db, self.clone(), pending.0));
    }

    pub fn enqueue(&self) {
        let _ = self.tx.send(SupMsg::Enqueue);
    }

    /// Send a message to the live process of a thread. False when none is live.
    pub fn send(&self, thread_id: &str, msg: DriverMsg) -> bool {
        let live = self.live.lock().ok();
        match live.as_ref().and_then(|l| l.get(thread_id)) {
            Some(h) => h.tx.send(msg).is_ok(),
            None => false,
        }
    }

    pub fn live_run(&self, thread_id: &str) -> Option<i64> {
        self.live.lock().ok().and_then(|l| l.get(thread_id).map(|h| h.run_id))
    }

    pub fn live_count(&self) -> usize {
        self.live.lock().map(|l| l.len()).unwrap_or(0)
    }

    pub fn held_for_memory(&self) -> bool {
        self.held.load(Ordering::Relaxed)
    }

    /// Queued runs are waiting because usage is at or above the threshold.
    pub fn held_for_usage(&self) -> bool {
        self.held_usage.load(Ordering::Relaxed)
    }

    /// Stop every live process (app exit). The runs stay live in the
    /// database, so the next launch resumes them instead of calling them
    /// stopped by you.
    pub fn stop_all(&self) {
        driver::SHUTTING_DOWN.store(true, Ordering::Relaxed);
        if let Ok(l) = self.live.lock() {
            for h in l.values() {
                let _ = h.tx.send(DriverMsg::Stop);
            }
        }
    }
}

async fn run_loop(app: AppHandle, db: Db, sup: Supervisor, mut rx: mpsc::UnboundedReceiver<SupMsg>) {
    // The first pass always comes after HOLD_RETRY at the latest: runs paused
    // by the last quit resume on it, and nothing enqueues at startup.
    let mut retry = Some(HOLD_RETRY);
    loop {
        let msg = match retry {
            Some(after) => tokio::time::timeout(after, rx.recv()).await,
            None => Ok(rx.recv().await),
        };
        match msg {
            Ok(None) => break,
            // A timeout retries held runs and resumes paused ones whose time came.
            Ok(Some(SupMsg::Finished)) | Ok(Some(SupMsg::Enqueue)) | Err(_) => {}
        }
        match guard::resume_due(&app, &db).await {
            Ok(n) if n > 0 => log::info!("supervisor: resuming {n} run(s) after a usage limit"),
            Ok(_) => {}
            Err(e) => log::warn!("supervisor: resuming paused runs failed: {e}"),
        }
        if let Err(e) = try_start(&app, &db, &sup).await {
            log::warn!("supervisor: {e}");
        }
        let waiting = match db.call(|c| store::any_waiting(c)).await {
            Ok(w) => w,
            Err(e) => {
                log::warn!("supervisor: checking for waiting runs failed: {e}");
                true
            }
        };
        // Memory and usage holds always have a queued run, so `waiting` covers them.
        retry = retry_after(waiting);
    }
}

/// With nothing queued or paused, the loop sleeps until a message arrives: a
/// new run always comes with `Enqueue`, and a run that pauses ends with `Finished`.
fn retry_after(waiting: bool) -> Option<Duration> {
    waiting.then_some(HOLD_RETRY)
}

pub fn max_concurrent(c: &rusqlite::Connection) -> i64 {
    crate::core::settings::value(c, MAX_CONCURRENT_KEY).and_then(|v| v.as_i64()).unwrap_or(DEFAULT_MAX_CONCURRENT).clamp(1, 4)
}

/// True when swap is nearly exhausted (macOS only; elsewhere never holds).
pub async fn memory_pressure() -> bool {
    #[cfg(target_os = "macos")]
    {
        let out = tokio::process::Command::new("sysctl").args(["-n", "vm.swapusage"]).output().await;
        if let Ok(o) = out {
            let s = String::from_utf8_lossy(&o.stdout);
            if let Some((total, free)) = parse_swapusage(&s) {
                return total > 0.0 && free / total < SWAP_FREE_MIN;
            }
        }
        false
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

async fn try_start(app: &AppHandle, db: &Db, sup: &Supervisor) -> AppResult<()> {
    loop {
        let max = db.call(|c| Ok(max_concurrent(c))).await?;
        if sup.live_count() as i64 >= max {
            return Ok(());
        }
        let (run_id, usage_hold) = db
            .call(|c| {
                let hold = usage_store::hold_now(c, now_epoch())?;
                let any_queued = store::next_queued(c, false)?.is_some();
                Ok((store::next_queued(c, hold)?, hold && any_queued))
            })
            .await?;
        sup.held_usage.store(usage_hold && run_id.is_none(), Ordering::Relaxed);
        let Some(run_id) = run_id else { return Ok(()) };
        if memory_pressure().await {
            sup.held.store(true, Ordering::Relaxed);
            return Ok(());
        }
        sup.held.store(false, Ordering::Relaxed);
        if !lifecycle::transition(app, db, run_id, RunState::Starting, None).await? {
            continue;
        }
        match build_ctx(app, db, run_id).await {
            Ok(ctx) => launch(sup, ctx),
            Err(e) => {
                lifecycle::transition(app, db, run_id, RunState::Failed, Some(e.to_string())).await?;
            }
        }
    }
}

async fn build_ctx(app: &AppHandle, db: &Db, run_id: i64) -> AppResult<DriverCtx> {
    let home = dirs::home_dir().ok_or_else(|| AppError::Internal("no home directory, so the path guard cannot run".into()))?;
    let (run, thread, resume, claude_override, budget, seq_start, system_prompt, roots, (prompt, auto_resume), new_session, fork_source, preamble) = db
        .call(move |c| {
            // Before the thread is read: a `/clear` run's first launch gets a new session id.
            let new_session = store::begin_new_session(c, run_id)?;
            let run = store::get_run(c, run_id)?;
            let thread = store::get_thread(c, &run.thread_id)?;
            let repo = store::get_repo(c, thread.repo_id)?;
            let resume = store::session_started(c, &thread.id)?;
            let fork_source = if resume { None } else { super::fork::pending_source(c, &thread.id)? };
            // A paused run resumes its session with a short nudge plus anything added meanwhile.
            let launch = super::lifecycle::launch_prompt(c, run_id, resume)?;
            // The first session after a rewind is told what came before.
            let preamble = super::rewind_note::launch_note(c, run_id, resume)?;
            let claude = crate::core::settings::value(c, CLAUDE_PATH_KEY).and_then(|v| v.as_str().map(str::to_string));
            let budget = crate::core::settings::value(c, MAX_BUDGET_KEY).and_then(|v| v.as_f64());
            let seq = store::next_seq(c, run_id)?;
            let rule = path_guard::prompt_rule(&thread.worktree_path, &repo.path);
            let mut system = format!("{}\n\n{rule}", system_prompt_sync(c, &repo));
            if let Some(note) = super::fork::fork_note_sync(c, &thread)? {
                system = format!("{system}\n\n{note}");
            }
            // Canonicalising touches the disk, so it runs here on the blocking pool.
            let roots = Roots::new(Path::new(&thread.worktree_path), Path::new(&repo.path), &home);
            Ok((run, thread, resume, claude, budget, seq, system, roots, launch, new_session, fork_source, preamble))
        })
        .await?;
    let fork_from = match fork_source {
        // A fork runs in a new worktree, so it names the source transcript by path.
        Some(sid) if thread.forked_from_thread_id.is_some() => Some(super::fork::session_ref(&sid).await),
        other => other,
    };
    let claude_path = driver::resolve_claude(claude_override.as_deref())?;
    let model = routing::cli_id(run.model.as_deref().unwrap_or(thread.model.as_str())).to_string();
    // Images go with a fresh prompt only; a resumed run's nudge doesn't repeat them.
    let images = if auto_resume { Vec::new() } else { run.images.clone() };
    Ok(DriverCtx {
        app: app.clone(),
        db: db.clone(),
        run_id,
        system_prompt,
        thread,
        prompt,
        model,
        auto_resume,
        seq_start,
        resume,
        claude_path,
        max_budget: budget,
        roots,
        new_session,
        images,
        fork_from,
        preamble,
    })
}

fn launch(sup: &Supervisor, ctx: DriverCtx) {
    let (tx, rx) = mpsc::unbounded_channel();
    let thread_id = ctx.thread.id.clone();
    let run_id = ctx.run_id;
    if let Ok(mut l) = sup.live.lock() {
        l.insert(thread_id.clone(), RunHandle { run_id, tx });
    }
    let live = sup.live.clone();
    let sup_tx = sup.tx.clone();
    let (app, db) = (ctx.app.clone(), ctx.db.clone());
    tauri::async_runtime::spawn(async move {
        // Run the driver in its own task so a panic is caught here and the
        // run fails instead of holding a slot and showing "working" forever.
        if let Err(e) = tauri::async_runtime::spawn(driver::drive(ctx, rx)).await {
            log::error!("agents: driver for run {run_id} crashed: {e}");
            let _ = lifecycle::transition(&app, &db, run_id, RunState::Failed, Some("the agent driver crashed".into())).await;
        }
        if let Ok(mut l) = live.lock() {
            if l.get(&thread_id).map(|h| h.run_id) == Some(run_id) {
                l.remove(&thread_id);
            }
        }
        let _ = sup_tx.send(SupMsg::Finished);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_retry_timer_is_armed_only_while_a_run_waits() {
        assert_eq!(retry_after(true), Some(HOLD_RETRY));
        assert_eq!(retry_after(false), None);
    }
}
