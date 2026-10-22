//! The one local preview Dossier runs at a time (8 GB machine): a thread's
//! dev server started from its worktree, outside the agent sandbox, as a
//! child process group Dossier owns. Starting another stops the previous one;
//! archiving or merging the thread and quitting the app stop it too.
//!
//! State lives here, not in the UI, so it survives navigation; each change
//! is emitted as `agents://local-preview` with the full status.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::Serialize;
use tauri::AppHandle;
use tauri_specta::Event as _;

use super::detect::{self, Pm};
use super::proc;
use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;
use crate::modules::agents::{gh, store};

const LOG_LINES: usize = 200;
const INSTALL_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const READY_TIMEOUT: Duration = Duration::from_secs(120);
const KILL_GRACE: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Idle,
    Installing,
    Starting,
    Running,
    Failed,
    Stopped,
}

#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "agents://local-preview")]
#[serde(rename_all = "camelCase")]
pub struct LocalPreviewStatus {
    pub thread_id: Option<String>,
    pub thread_title: Option<String>,
    pub phase: Phase,
    pub url: Option<String>,
    pub port: Option<u16>,
    pub command: Option<String>,
    pub started_at: Option<String>,
    pub error: Option<String>,
    /// The last 200 output lines (install and dev server).
    pub log: Vec<String>,
}

struct Slot {
    gen: u64,
    thread_id: Option<String>,
    thread_title: Option<String>,
    phase: Phase,
    url: Option<String>,
    port: Option<u16>,
    command: Option<String>,
    started_at: Option<String>,
    error: Option<String>,
    log: VecDeque<String>,
    pgid: Option<i32>,
}

fn slot() -> &'static Mutex<Slot> {
    static S: OnceLock<Mutex<Slot>> = OnceLock::new();
    S.get_or_init(|| {
        Mutex::new(Slot {
            gen: 0, thread_id: None, thread_title: None, phase: Phase::Idle, url: None, port: None,
            command: None, started_at: None, error: None, log: VecDeque::new(), pgid: None,
        })
    })
}

fn snapshot(s: &Slot) -> LocalPreviewStatus {
    LocalPreviewStatus {
        thread_id: s.thread_id.clone(),
        thread_title: s.thread_title.clone(),
        phase: s.phase,
        url: s.url.clone(),
        port: s.port,
        command: s.command.clone(),
        started_at: s.started_at.clone(),
        error: s.error.clone(),
        log: s.log.iter().cloned().collect(),
    }
}

pub fn status() -> LocalPreviewStatus {
    slot().lock().map(|s| snapshot(&s)).unwrap_or_else(|p| snapshot(&p.into_inner()))
}

/// Change the slot only while `gen` is still the current preview.
fn update(gen: u64, f: impl FnOnce(&mut Slot)) -> bool {
    match slot().lock() {
        Ok(mut s) if s.gen == gen => {
            f(&mut s);
            true
        }
        _ => false,
    }
}

fn emit(app: &AppHandle) {
    if let Err(e) = status().emit(app) {
        log::warn!("local preview event failed: {e}");
    }
}

fn push_log(gen: u64, line: String) {
    update(gen, |s| {
        s.log.push_back(line);
        while s.log.len() > LOG_LINES {
            s.log.pop_front();
        }
    });
}

fn fail(app: &AppHandle, gen: u64, why: String) {
    let pgid = slot().lock().ok().filter(|s| s.gen == gen).and_then(|s| s.pgid);
    if let Some(p) = pgid {
        proc::kill_group(p, KILL_GRACE);
    }
    if update(gen, |s| {
        s.phase = Phase::Failed;
        s.error = Some(why);
        s.pgid = None;
    }) {
        emit(app);
    }
}

/// What a start needs, checked before anything runs.
struct Plan {
    dir: PathBuf,
    pm: Pm,
    has_lock: bool,
    script: &'static str,
    needs_install: bool,
}

fn plan_for(dir: &Path) -> AppResult<Plan> {
    if !dir.is_dir() {
        return Err(AppError::invalid("the thread's worktree no longer exists"));
    }
    let pkg = dir.join("package.json");
    let meta = std::fs::metadata(&pkg).map_err(|_| AppError::invalid("the worktree has no package.json, so there is no dev server to run"))?;
    if meta.len() > detect::MAX_PACKAGE_JSON {
        return Err(AppError::invalid("package.json is too large to read"));
    }
    let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&pkg)?)
        .map_err(|_| AppError::invalid("package.json is not valid JSON"))?;
    let script = detect::pick_script(&json).ok_or_else(|| AppError::invalid("package.json has no dev or start script, so Dossier will not run anything"))?;
    let names: Vec<String> = std::fs::read_dir(dir)?.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let (pm, has_lock) = detect::package_manager(&refs);
    Ok(Plan { dir: dir.to_path_buf(), pm, has_lock, script, needs_install: !dir.join("node_modules").is_dir() })
}

/// Stop whatever runs now, then start the thread's dev server. Returns at
/// once; progress arrives as events. The generation identifies this start.
pub async fn start(app: &AppHandle, db: &Db, thread_id: &str) -> AppResult<(u64, LocalPreviewStatus)> {
    gh::check_thread_id(thread_id)?;
    let id = thread_id.to_string();
    let thread = db.call(move |c| store::get_thread(c, &id)).await?;
    if thread.archived {
        return Err(AppError::invalid("unarchive the thread first"));
    }
    let dir = PathBuf::from(&thread.worktree_path);
    let plan = tokio::task::spawn_blocking(move || plan_for(&dir)).await??;
    stop();
    let gen = {
        let mut s = slot().lock().map_err(|_| AppError::Internal("local preview state is unavailable".into()))?;
        s.gen += 1;
        s.thread_id = Some(thread.id.clone());
        s.thread_title = Some(thread.title.clone());
        s.phase = if plan.needs_install { Phase::Installing } else { Phase::Starting };
        s.url = None;
        s.port = None;
        s.command = None;
        s.error = None;
        s.log.clear();
        s.pgid = None;
        s.started_at = Some(now_rfc3339());
        s.gen
    };
    emit(app);
    let app2 = app.clone();
    tauri::async_runtime::spawn(async move { run(app2, gen, plan).await });
    Ok((gen, status()))
}

async fn run(app: AppHandle, gen: u64, plan: Plan) {
    if plan.needs_install {
        if let Err(why) = install(gen, &plan).await {
            fail(&app, gen, why);
            return;
        }
    }
    let Some(port) = proc::free_port().await else {
        fail(&app, gen, "no free port between 3100 and 3199".into());
        return;
    };
    let args = detect::run_args(plan.pm, plan.script, port);
    let command = detect::describe(plan.pm, &args);
    push_log(gen, format!("$ {command}"));
    let mut child = match proc::spawn(plan.pm.program(), &args, &plan.dir, Some(port)) {
        Ok(c) => c,
        Err(e) => return fail(&app, gen, e.to_string()),
    };
    let pgid = child.id().map(|p| p as i32);
    proc::pipe(child.stdout.take(), move |l| push_log(gen, l));
    proc::pipe(child.stderr.take(), move |l| push_log(gen, l));
    let url = format!("http://localhost:{port}");
    if !update(gen, |s| {
        s.phase = Phase::Starting;
        s.port = Some(port);
        s.command = Some(command);
        s.pgid = pgid;
    }) {
        if let Some(p) = pgid {
            proc::kill_group(p, KILL_GRACE);
        }
        return;
    }
    emit(&app);
    wait_ready(&app, gen, &mut child, port, url).await;
    let code = child.wait().await.ok().and_then(|s| s.code());
    let ended = update(gen, |s| {
        if matches!(s.phase, Phase::Running | Phase::Starting) {
            s.phase = Phase::Stopped;
            s.error = Some(format!("the dev server exited{}", code.map(|c| format!(" (code {c})")).unwrap_or_default()));
            s.pgid = None;
        }
    });
    if ended {
        emit(&app);
    }
}

/// Poll the port until it answers, the process exits or the timeout passes.
async fn wait_ready(app: &AppHandle, gen: u64, child: &mut tokio::process::Child, port: u16, url: String) {
    let deadline = tokio::time::Instant::now() + READY_TIMEOUT;
    loop {
        if let Ok(Some(st)) = child.try_wait() {
            let code = st.code().map(|c| c.to_string()).unwrap_or_else(|| "a signal".into());
            return fail(app, gen, format!("the dev server exited before it answered (code {code})"));
        }
        if proc::port_answers(port).await {
            if update(gen, |s| {
                s.phase = Phase::Running;
                s.url = Some(url);
            }) {
                emit(app);
            }
            return;
        }
        if tokio::time::Instant::now() >= deadline {
            return fail(app, gen, format!("nothing answered on port {port} within {} seconds", READY_TIMEOUT.as_secs()));
        }
        if slot().lock().map(|s| s.gen != gen).unwrap_or(true) {
            return;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

async fn install(gen: u64, plan: &Plan) -> Result<(), String> {
    let args = detect::install_args(plan.pm, plan.has_lock);
    push_log(gen, format!("$ {}", detect::describe(plan.pm, &args)));
    let mut child = proc::spawn(plan.pm.program(), &args, &plan.dir, None).map_err(|e| e.to_string())?;
    let pgid = child.id().map(|p| p as i32);
    if !update(gen, |s| s.pgid = pgid) {
        // Stopped or replaced before the pgid was recorded: nothing else would kill it.
        if let Some(p) = pgid {
            proc::kill_group(p, KILL_GRACE);
        }
        return Err("the preview was stopped".into());
    }
    proc::pipe(child.stdout.take(), move |l| push_log(gen, l));
    proc::pipe(child.stderr.take(), move |l| push_log(gen, l));
    match tokio::time::timeout(INSTALL_TIMEOUT, child.wait()).await {
        Ok(Ok(st)) if st.success() => {
            update(gen, |s| s.pgid = None);
            Ok(())
        }
        Ok(Ok(st)) => Err(format!("the install failed (code {})", st.code().map(|c| c.to_string()).unwrap_or_else(|| "?".into()))),
        Ok(Err(e)) => Err(format!("the install could not be watched: {e}")),
        Err(_) => Err(format!("the install took longer than {} minutes", INSTALL_TIMEOUT.as_secs() / 60)),
    }
}

/// Stop the current preview, if any. The slot keeps its log for viewing.
pub fn stop() -> bool {
    let Ok(mut s) = slot().lock() else { return false };
    let live = matches!(s.phase, Phase::Installing | Phase::Starting | Phase::Running);
    if let Some(p) = s.pgid.take() {
        proc::kill_group(p, KILL_GRACE);
    }
    s.gen += 1;
    if live {
        s.phase = Phase::Stopped;
        s.error = None;
    }
    live
}

/// Stop and announce, for the UI's Stop button.
pub fn stop_and_emit(app: &AppHandle) -> LocalPreviewStatus {
    stop();
    emit(app);
    status()
}

/// Archiving or merging a thread stops its preview.
pub fn stop_for_thread(app: &AppHandle, thread_id: &str) {
    let mine = slot().lock().map(|s| s.thread_id.as_deref() == Some(thread_id)).unwrap_or(false);
    if mine && stop() {
        emit(app);
    }
}

/// App exit: kill the group without waiting for events.
pub fn shutdown() {
    if let Ok(mut s) = slot().lock() {
        if let Some(p) = s.pgid.take() {
            proc::kill_group(p, Duration::from_millis(300));
            std::thread::sleep(Duration::from_millis(400));
        }
    }
}

/// Start for a help request and wait until it answers or fails: the URL, or
/// a sentence with the log tail.
pub async fn start_and_wait(app: &AppHandle, db: &Db, thread_id: &str) -> Result<String, String> {
    let (gen, _) = start(app, db, thread_id).await.map_err(|e| e.to_string())?;
    let deadline = tokio::time::Instant::now() + INSTALL_TIMEOUT + READY_TIMEOUT + Duration::from_secs(30);
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let (same, st) = match slot().lock() {
            Ok(s) => (s.gen == gen, snapshot(&s)),
            Err(_) => return Err("local preview state is unavailable".into()),
        };
        if !same {
            return Err("the local preview was stopped or replaced before it was ready".into());
        }
        match st.phase {
            Phase::Running => return st.url.ok_or_else(|| "the dev server answered but has no URL".into()),
            Phase::Failed | Phase::Stopped => {
                let tail = st.log.iter().rev().take(30).rev().cloned().collect::<Vec<_>>().join("\n");
                return Err(format!("{}. Last output:\n{tail}", st.error.unwrap_or_else(|| "it stopped".into())));
            }
            _ if tokio::time::Instant::now() >= deadline => return Err("the local preview did not become ready in time".into()),
            _ => {}
        }
    }
}
