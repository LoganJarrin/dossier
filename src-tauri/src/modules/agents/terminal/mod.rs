//! The thread page's terminal: the owner's own login shell running in the
//! thread's worktree, unsandboxed, one or more per thread, at most
//! [`registry::MAX_LIVE`] app-wide. Output goes to the webview as
//! `agents://term-output` batches; scrollback lives in the webview only.
//! Closing the tab, archiving the thread or quitting the app kills the shell.
//!
//! Layout: `registry` (pure: ids, owners, the cap), `batch` (pure: UTF-8
//! safe output batches), `pty` (spawning the shell), `session` (reader,
//! waiter and batching for one shell) and `commands`.

pub mod batch;
pub mod commands;
pub mod pty;
pub mod registry;
pub mod session;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use serde::Serialize;
use tauri::AppHandle;
use tauri_specta::Event as _;

use self::registry::{Registry, MAX_LIVE};
use self::session::{Next, Session};
use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::modules::agents::{gh, store};

#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "agents://term-output")]
#[serde(rename_all = "camelCase")]
pub struct TermOutput {
    pub id: u32,
    pub data: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum TermEnd {
    /// The shell exited on its own (`exit`, Ctrl-D).
    Exited,
    /// Its thread was archived.
    Archived,
}

#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "agents://term-exit")]
#[serde(rename_all = "camelCase")]
pub struct TermExit {
    pub id: u32,
    pub code: Option<u32>,
    pub end: TermEnd,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TermInfo {
    pub id: u32,
    pub thread_id: String,
    /// False once the shell exited; the tab stays until it is closed.
    pub live: bool,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TermOpened {
    pub id: u32,
    pub shell: String,
    pub cwd: String,
}

fn reg() -> MutexGuard<'static, Registry<Arc<Session>>> {
    static R: OnceLock<Mutex<Registry<Arc<Session>>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(Registry::default())).lock().unwrap_or_else(|p| p.into_inner())
}

fn at_cap() -> AppError {
    AppError::Conflict(format!("Dossier runs at most {MAX_LIVE} terminals at a time. Close one first."))
}

fn session(id: u32) -> AppResult<Arc<Session>> {
    reg().get(id).map(|e| e.handle.clone()).ok_or_else(|| AppError::not_found("terminal"))
}

/// Start the owner's login shell in the thread's worktree.
pub async fn open(app: &AppHandle, db: &Db, thread_id: &str, cols: u16, rows: u16) -> AppResult<TermOpened> {
    gh::check_thread_id(thread_id)?;
    let tid = thread_id.to_string();
    let thread = db.call(move |c| store::get_thread(c, &tid)).await?;
    if thread.archived {
        return Err(AppError::invalid("unarchive the thread to open a terminal in it"));
    }
    // A side chat shares its parent's worktree and is archived without the
    // archive side effects, so its shells would outlive it.
    if thread.side_of_thread_id.is_some() {
        return Err(AppError::invalid("open the terminal from the thread this side chat belongs to"));
    }
    if !reg().has_room() {
        return Err(at_cap());
    }
    let dir = PathBuf::from(&thread.worktree_path);
    let shell = pty::shell();
    let (sh, cwd) = (shell.clone(), dir.clone());
    let sess = tokio::task::spawn_blocking(move || {
        let cwd = cwd.canonicalize().ok().filter(|d| d.is_dir()).ok_or_else(|| AppError::invalid("the thread's worktree no longer exists"))?;
        let sp = pty::spawn(&sh, &cwd, cols, rows)?;
        Session::start(sp)
    })
    .await??;
    let inserted = reg().insert(thread_id, sess.clone());
    let id = match inserted {
        Ok(id) => id,
        Err((_, s)) => {
            s.kill();
            return Err(at_cap());
        }
    };
    let app2 = app.clone();
    let shared = sess.shared.clone();
    tauri::async_runtime::spawn(async move {
        let a = app2.clone();
        let end = session::flush_loop(shared, move |data| TermOutput { id, data }.emit(&a).is_ok()).await;
        if let Next::Exited(code) = end {
            reg().mark_exited(id);
            if let Err(e) = (TermExit { id, code, end: TermEnd::Exited }).emit(&app2) {
                log::warn!("terminal exit event failed: {e}");
            }
        }
    });
    Ok(TermOpened { id, shell: shell.to_string_lossy().into_owned(), cwd: dir.to_string_lossy().into_owned() })
}

pub async fn write(id: u32, data: String) -> AppResult<()> {
    if data.len() > commands::MAX_INPUT {
        return Err(AppError::invalid("too much input at once"));
    }
    let s = session(id)?;
    tokio::task::spawn_blocking(move || s.write(data.as_bytes())).await?
}

pub async fn resize(id: u32, cols: u16, rows: u16) -> AppResult<()> {
    let s = session(id)?;
    tokio::task::spawn_blocking(move || s.resize(cols, rows)).await?
}

/// The tab closed: kill its shell and forget it.
pub fn close(id: u32) {
    let entry = reg().remove(id);
    if let Some(e) = entry {
        e.handle.kill();
    }
}

/// A thread's terminals, for the panel to reattach after a reload.
pub fn list(thread_id: &str) -> Vec<TermInfo> {
    reg().for_thread(thread_id).into_iter().map(|(id, live)| TermInfo { id, thread_id: thread_id.to_string(), live }).collect()
}

/// Archiving a thread kills its terminals.
pub fn close_for_thread(app: &AppHandle, thread_id: &str) {
    let gone = reg().remove_thread(thread_id);
    for (id, e) in gone {
        e.handle.kill();
        if let Err(err) = (TermExit { id, code: None, end: TermEnd::Archived }).emit(app) {
            log::warn!("terminal exit event failed: {err}");
        }
    }
}

/// App exit: hang up every shell, then SIGKILL what is left.
pub fn shutdown() {
    let all = reg().drain();
    if all.is_empty() {
        return;
    }
    for (_, e) in &all {
        e.handle.hang_up();
    }
    std::thread::sleep(Duration::from_millis(300));
    for (_, e) in &all {
        e.handle.kill_now_if_running();
    }
}
