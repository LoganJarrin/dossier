//! The local control API (Settings → Agents, off by default): scripts, the
//! `dossier` shell CLI and other Claude sessions list, start, message and
//! wait on Dossier threads. Its own listener on 127.0.0.1 (not the hooks
//! listener, which agent runs call), started only while enabled.
//!
//! Hardening: loopback peers only; a 64-hex bearer token (macOS keychain,
//! mirrored to `cli.json` with mode 0600 for local tools) compared in
//! constant time; requests with an `Origin` header or a foreign Host
//! refused (browser CSRF, DNS rebinding); 1 MB bodies, 16 KB
//! heads, a 10 s read deadline and 16 connections at once. Agent runs can't
//! read the token: their sandbox denies the home folder except toolchain
//! folders, and the path guard keeps file tools in the worktree.
//! Runs don't pass `--strict-mcp-config`, though, so an MCP entry for this
//! server the owner adds with user scope (or inside a repository) would
//! reach them; Settings warns against that.
//!
//! `http` (reading and the gate), `api` (operations and REST routes),
//! `mcp` (the same as MCP tools at `/mcp`), `files` (`cli.json`, the shell
//! CLI) and `commands` (Settings).

pub mod api;
pub mod commands;
pub mod files;
pub mod http;
pub mod mcp;

use std::future::Future;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;

use super::model::Thread;
use super::supervisor::Supervisor;
use super::threads::{self, StartInput};
use super::AgentsState;
use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::{secrets, settings};
use files::CliState;
use http::Response;

pub const ENABLED_KEY: &str = "agents.control.enabled";
pub const PORT_KEY: &str = "agents.control.port";
pub const TOKEN_SECRET: &str = "agents.control.token";
const MAX_CONNECTIONS: usize = 16;
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

/// The app side of `api::Ops`: the UI's own thread functions.
pub struct AppOps {
    app: AppHandle,
    db: Db,
    supervisor: Supervisor,
    stopped: Arc<AtomicBool>,
}

impl api::Ops for AppOps {
    fn db(&self) -> &Db {
        &self.db
    }

    fn start(&self, input: StartInput) -> impl Future<Output = AppResult<Thread>> + Send {
        threads::start_thread(&self.app, &self.db, &self.supervisor, input)
    }

    fn send(&self, thread_id: String, message: String) -> impl Future<Output = AppResult<Thread>> + Send {
        threads::send_follow_up(&self.app, &self.db, &self.supervisor, thread_id, message)
    }

    fn stopping(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }
}

struct Running {
    port: u16,
    /// Swapped in place by "Rotate token", so the listener keeps its port.
    token: Arc<Mutex<String>>,
    stopped: Arc<AtomicBool>,
    task: tauri::async_runtime::JoinHandle<()>,
}

fn running() -> &'static Mutex<Option<Running>> {
    static RUNNING: OnceLock<Mutex<Option<Running>>> = OnceLock::new();
    RUNNING.get_or_init(|| Mutex::new(None))
}

fn with_running<T>(f: impl FnOnce(&mut Option<Running>) -> T) -> T {
    let mut g = running().lock().unwrap_or_else(|e| e.into_inner());
    f(&mut g)
}

/// Why the last start failed, for Settings.
fn last_error() -> &'static Mutex<Option<String>> {
    static ERR: OnceLock<Mutex<Option<String>>> = OnceLock::new();
    ERR.get_or_init(|| Mutex::new(None))
}

fn set_error(e: Option<String>) {
    *last_error().lock().unwrap_or_else(|e| e.into_inner()) = e;
}

/// Starting, stopping and rotating one at a time.
static LIFECYCLE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// 64 hex characters (two v4 UUIDs: 244 random bits).
pub fn new_token() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

fn valid_token(t: &str) -> bool {
    t.len() == 64 && t.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn config_path(app: &AppHandle) -> AppResult<PathBuf> {
    let dir = app.path().app_data_dir().map_err(|e| AppError::Internal(format!("no app data folder: {e}")))?;
    Ok(dir.join(files::CONFIG_FILE))
}

fn home() -> AppResult<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).ok_or_else(|| AppError::Internal("HOME is not set".into()))
}

/// Keychain calls can block on a macOS prompt; keep them off the async threads.
async fn keychain<T: Send + 'static>(f: impl FnOnce() -> AppResult<T> + Send + 'static) -> AppResult<T> {
    tokio::task::spawn_blocking(f).await?
}

pub fn running_port() -> Option<u16> {
    with_running(|r| r.as_ref().map(|r| r.port))
}

fn running_token() -> Option<String> {
    with_running(|r| r.as_ref().and_then(|r| r.token.lock().ok().map(|t| t.clone())))
}

async fn bind(db: &Db) -> AppResult<TcpListener> {
    let saved = db.call(|c| Ok(settings::value(c, PORT_KEY).and_then(|v| v.as_u64()).and_then(|p| u16::try_from(p).ok()))).await?;
    if let Some(p) = saved.filter(|p| *p != 0) {
        if let Ok(l) = TcpListener::bind(("127.0.0.1", p)).await {
            return Ok(l);
        }
    }
    Ok(TcpListener::bind(("127.0.0.1", 0)).await?)
}

/// Start the listener unless it runs already; returns its port. The token
/// comes from the keychain (a new one when there is none), the port is the
/// saved one when it is free, and `cli.json` is rewritten either way.
pub async fn start(app: &AppHandle, db: &Db) -> AppResult<u16> {
    let _guard = LIFECYCLE.lock().await;
    if let Some(port) = running_port() {
        return Ok(port);
    }
    let supervisor = app
        .try_state::<AgentsState>()
        .map(|s| s.supervisor.clone())
        .ok_or_else(|| AppError::Internal("agents are not set up yet".into()))?;
    let token = match keychain(|| secrets::get(TOKEN_SECRET)).await? {
        Some(t) if valid_token(&t) => t,
        _ => {
            let t = new_token();
            let t2 = t.clone();
            keychain(move || secrets::set(TOKEN_SECRET, &t2)).await?;
            t
        }
    };
    let listener = bind(db).await?;
    let port = listener.local_addr()?.port();
    db.call(move |c| settings::put(c, PORT_KEY, &serde_json::json!(port))).await?;
    files::write_config(&config_path(app)?, port, &token)?;
    let token = Arc::new(Mutex::new(token));
    let stopped = Arc::new(AtomicBool::new(false));
    let ops = Arc::new(AppOps { app: app.clone(), db: db.clone(), supervisor, stopped: stopped.clone() });
    let task = tauri::async_runtime::spawn(accept_loop(listener, ops, port, token.clone()));
    with_running(|r| *r = Some(Running { port, token, stopped, task }));
    set_error(None);
    Ok(port)
}

/// Close the listener; waits in progress return early.
fn stop() {
    if let Some(r) = with_running(|r| r.take()) {
        r.stopped.store(true, Ordering::Relaxed);
        r.task.abort();
    }
}

pub async fn set_enabled(app: &AppHandle, db: &Db, on: bool) -> AppResult<()> {
    if on {
        db.call(|c| settings::put(c, ENABLED_KEY, &serde_json::json!(true))).await?;
        if let Err(e) = start(app, db).await {
            set_error(Some(e.to_string()));
            db.call(|c| settings::put(c, ENABLED_KEY, &serde_json::json!(false))).await?;
            return Err(e);
        }
        return Ok(());
    }
    let _guard = LIFECYCLE.lock().await;
    stop();
    db.call(|c| settings::put(c, ENABLED_KEY, &serde_json::json!(false))).await?;
    files::remove_config(&config_path(app)?)?;
    keychain(|| secrets::delete(TOKEN_SECRET)).await?;
    set_error(None);
    Ok(())
}

/// A new token for the running listener, the keychain and `cli.json`; the
/// old one stops working at once.
pub async fn rotate(app: &AppHandle) -> AppResult<()> {
    let _guard = LIFECYCLE.lock().await;
    let Some(port) = running_port() else { return Err(AppError::invalid("turn the local API on first")) };
    let t = new_token();
    let t2 = t.clone();
    keychain(move || secrets::set(TOKEN_SECRET, &t2)).await?;
    with_running(|r| {
        if let Some(r) = r.as_ref() {
            if let Ok(mut tok) = r.token.lock() {
                *tok = t.clone();
            }
        }
    });
    files::write_config(&config_path(app)?, port, &t)
}

/// Start on launch when the owner left it on.
pub fn setup(app: AppHandle, db: Db) {
    tauri::async_runtime::spawn(async move {
        let on = db.call(|c| Ok(settings::value(c, ENABLED_KEY).and_then(|v| v.as_bool()).unwrap_or(false))).await.unwrap_or(false);
        if !on {
            return;
        }
        match start(&app, &db).await {
            Ok(port) => log::info!("agents: control API on 127.0.0.1:{port}"),
            Err(e) => {
                log::warn!("agents: control API did not start: {e}");
                set_error(Some(e.to_string()));
            }
        }
    });
}

async fn accept_loop(listener: TcpListener, ops: Arc<AppOps>, port: u16, token: Arc<Mutex<String>>) {
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        match listener.accept().await {
            Ok((stream, addr)) => {
                if !addr.ip().is_loopback() {
                    continue;
                }
                let permit = slots.clone().try_acquire_owned().ok();
                let (ops, token) = (ops.clone(), token.clone());
                tauri::async_runtime::spawn(async move {
                    match permit {
                        Some(_held) => serve(stream, addr.ip(), &*ops, port, &token).await,
                        None => reply(stream, &Response::error(503, "busy", "too many connections")).await,
                    }
                });
            }
            Err(e) => {
                log::warn!("control API accept failed: {e}");
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    }
}

async fn reply(mut stream: TcpStream, resp: &Response) {
    let bytes = http::render(resp);
    let _ = tokio::time::timeout(WRITE_TIMEOUT, stream.write_all(bytes.as_bytes())).await;
    let _ = stream.shutdown().await;
}

async fn serve<O: api::Ops>(mut stream: TcpStream, peer: IpAddr, ops: &O, port: u16, token: &Mutex<String>) {
    let resp = match http::read_request(&mut stream, http::READ_TIMEOUT).await {
        Err(e) => match http::read_error_response(e) {
            Some(r) => r,
            None => return,
        },
        Ok(req) => {
            let current = token.lock().map(|t| t.clone()).unwrap_or_default();
            match http::gate(peer, &req, port, &current) {
                Err(r) => r,
                Ok(()) if ops.stopping() => Response::error(503, "stopped", "the local API was turned off"),
                Ok(()) => api::handle(ops, &req).await,
            }
        }
    };
    reply(stream, &resp).await;
}

/// What Settings shows. The token itself only crosses to the webview
/// through `agents_control_reveal_token`.
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ControlStatus {
    pub enabled: bool,
    pub running: bool,
    pub port: Option<u16>,
    /// Dots and the token's last 4 characters.
    pub masked_token: Option<String>,
    pub config_path: Option<String>,
    pub cli_path: Option<String>,
    pub cli: CliState,
    /// Why the API is enabled but not running.
    pub error: Option<String>,
}

pub fn mask(token: &str) -> String {
    let tail: String = token.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("••••••••••••{tail}")
}

pub async fn status(app: &AppHandle, db: &Db) -> AppResult<ControlStatus> {
    let enabled = db.read(|c| Ok(settings::value(c, ENABLED_KEY).and_then(|v| v.as_bool()).unwrap_or(false))).await?;
    let cli_path = home().ok().map(|h| files::cli_path(&h));
    Ok(ControlStatus {
        enabled,
        running: running_port().is_some(),
        port: running_port(),
        masked_token: running_token().map(|t| mask(&t)),
        config_path: config_path(app).ok().map(|p| p.to_string_lossy().to_string()),
        cli: cli_path.as_deref().map_or(CliState::Missing, files::cli_state),
        cli_path: cli_path.map(|p| p.to_string_lossy().to_string()),
        error: if enabled { last_error().lock().ok().and_then(|e| e.clone()) } else { None },
    })
}

pub fn reveal_token() -> AppResult<String> {
    running_token().ok_or_else(|| AppError::invalid("turn the local API on first"))
}

pub fn install_cli() -> AppResult<CliState> {
    files::install_cli(&files::cli_path(&home()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_64_hex_and_masked_to_4() {
        let t = new_token();
        assert!(valid_token(&t));
        assert_ne!(t, new_token());
        assert!(!valid_token("abc"));
        assert_eq!(mask("0123456789abcdef"), "••••••••••••cdef");
    }
}
