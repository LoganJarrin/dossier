//! Per-repo `claude remote-control` processes (opt-in), supervised with
//! backoff, plus the remote-session listing commands.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, State};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::watch;

use crate::core::db::Db;
use crate::core::jobs;
use crate::core::error::AppResult;
use crate::core::AppState;

use super::activity;
use super::driver;
use crate::core::text::tail;
use super::model::{remote_from_row, RemoteSession, Repo};
use super::repos;
use super::AgentsState;

#[derive(Default, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RemoteStatus {
    pub running: bool,
    pub restarts: u32,
    pub last_error: Option<String>,
    pub started_at: Option<String>,
}

const BACKOFF_START: Duration = Duration::from_secs(5);
const BACKOFF_MAX: Duration = Duration::from_secs(300);
/// A process that ran at least this long was healthy, so backoff starts over.
const RAN_LONG: Duration = Duration::from_secs(60);

struct Proc {
    stop: watch::Sender<bool>,
    status: Arc<Mutex<RemoteStatus>>,
}

#[derive(Default, Clone)]
pub struct RemoteControl {
    procs: Arc<Mutex<HashMap<i64, Proc>>>,
}

impl RemoteControl {
    pub fn statuses(&self) -> HashMap<i64, RemoteStatus> {
        self.procs
            .lock()
            .map(|p| p.iter().map(|(k, v)| (*k, v.status.lock().map(|s| s.clone()).unwrap_or_default())).collect())
            .unwrap_or_default()
    }

    pub fn stop_all(&self) {
        if let Ok(p) = self.procs.lock() {
            for proc_ in p.values() {
                let _ = proc_.stop.send(true);
            }
        }
    }

    /// Start processes for repos with the toggle on and stop the rest.
    pub async fn sync(&self, db: &Db) -> AppResult<()> {
        let repos = db.call(|c| repos::list_sync(c)).await?;
        let claude = db.call(|c| Ok(crate::core::settings::value(c, super::supervisor::CLAUDE_PATH_KEY).and_then(|v| v.as_str().map(str::to_string)))).await?;
        let wanted: Vec<&Repo> = repos.iter().filter(|r| r.enabled && r.remote_control).collect();
        let mut procs = self.procs.lock().map_err(|_| crate::core::error::AppError::Internal("remote lock poisoned".into()))?;
        let keep: Vec<i64> = wanted.iter().map(|r| r.id).collect();
        for (id, p) in procs.iter() {
            if !keep.contains(id) {
                let _ = p.stop.send(true);
            }
        }
        procs.retain(|id, _| keep.contains(id));
        for repo in wanted {
            // A supervisor that gave up (claude missing, spawn failed) has dropped its
            // receiver; replace it so this sync retries.
            if procs.get(&repo.id).is_some_and(|p| !p.stop.is_closed()) {
                continue;
            }
            let (stop_tx, stop_rx) = watch::channel(false);
            let status = Arc::new(Mutex::new(RemoteStatus::default()));
            procs.insert(repo.id, Proc { stop: stop_tx, status: status.clone() });
            tauri::async_runtime::spawn(supervise(repo.clone(), claude.clone(), status, stop_rx));
        }
        Ok(())
    }
}

async fn supervise(repo: Repo, claude: Option<String>, status: Arc<Mutex<RemoteStatus>>, mut stop: watch::Receiver<bool>) {
    let mut backoff: Option<Duration> = None;
    loop {
        if *stop.borrow() {
            break;
        }
        let bin = match driver::resolve_claude(claude.as_deref()) {
            Ok(b) => b,
            Err(e) => {
                set_err(&status, e.to_string());
                break;
            }
        };
        let child = tokio::process::Command::new(bin)
            .args(["remote-control", "--spawn", "worktree", "--permission-mode", "auto", "--name", &repo.name])
            .current_dir(&repo.path)
            .env("PATH", crate::core::proc::augmented_path())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(e) => {
                set_err(&status, format!("could not start remote-control: {e}"));
                break;
            }
        };
        let started = Instant::now();
        if let Ok(mut s) = status.lock() {
            s.running = true;
            s.started_at = Some(crate::core::time::now_rfc3339());
        }
        let errbuf = Arc::new(Mutex::new(String::new()));
        if let Some(e) = child.stderr.take() {
            pipe_lines(e, repo.name.clone(), errbuf.clone());
        }
        if let Some(o) = child.stdout.take() {
            pipe_lines(o, repo.name.clone(), errbuf.clone());
        }
        let exited = tokio::select! {
            r = child.wait() => r.ok(),
            _ = stop.changed() => {
                let _ = child.start_kill();
                let _ = child.wait().await;
                None
            }
        };
        if let Ok(mut s) = status.lock() {
            s.running = false;
        }
        if *stop.borrow() {
            break;
        }
        let wait = restart_wait(backoff, started.elapsed());
        backoff = Some(wait);
        let err_tail = errbuf.lock().map(|b| tail(&b, 600)).unwrap_or_default();
        set_err(&status, format!("exited ({}): {err_tail}", exited.map(|s| s.to_string()).unwrap_or_else(|| "?".into())));
        if let Ok(mut s) = status.lock() {
            s.restarts += 1;
        }
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = stop.changed() => break,
        }
    }
}

/// Wait before a restart: from the start after the first exit or a long run,
/// else double the last wait up to the cap.
fn restart_wait(last: Option<Duration>, ran: Duration) -> Duration {
    match last {
        Some(w) if ran < RAN_LONG => (w * 2).min(BACKOFF_MAX),
        _ => BACKOFF_START,
    }
}

/// Log a child's output and keep a bounded tail for the status panel.
fn pipe_lines<R: tokio::io::AsyncRead + Unpin + Send + 'static>(reader: R, name: String, buf: Arc<Mutex<String>>) {
    tauri::async_runtime::spawn(async move {
        let mut lines = BufReader::new(reader).lines();
        while let Ok(Some(l)) = lines.next_line().await {
            log::info!("remote-control[{name}]: {l}");
            if let Ok(mut b) = buf.lock() {
                b.push_str(&l);
                b.push('\n');
                if b.len() > 8000 {
                    let keep = b.len() - 4000;
                    let keep = (keep..b.len()).find(|i| b.is_char_boundary(*i)).unwrap_or(keep);
                    b.drain(..keep);
                }
            }
        }
    });
}

fn set_err(status: &Arc<Mutex<RemoteStatus>>, msg: String) {
    if let Ok(mut s) = status.lock() {
        s.last_error = Some(msg);
        s.running = false;
    }
}

#[tauri::command]
#[specta::specta]
pub async fn agents_remote_control_status(agents: State<'_, AgentsState>) -> AppResult<HashMap<i64, RemoteStatus>> {
    Ok(agents.remote.statuses())
}

#[tauri::command]
#[specta::specta]
pub async fn agents_remote_sessions_list(state: State<'_, AppState>) -> AppResult<Vec<RemoteSession>> {
    state
        .db
        .call(|c| {
            let mut st = c.prepare(
                "SELECT s.id, s.source, s.session_id, s.repo_id, r.name, s.cwd, s.branch, s.title, s.state, s.last_message, s.url, s.updated_at
                 FROM agents_remote_sessions s LEFT JOIN agents_repos r ON r.id = s.repo_id
                 WHERE NOT (s.source = 'hook' AND s.repo_id IS NULL AND (s.cwd = '/' OR s.cwd LIKE '%/dossier-llm'))
                 ORDER BY s.updated_at DESC LIMIT 100",
            )?;
            let v = st.query_map([], remote_from_row)?.collect::<Result<Vec<_>, _>>()?;
            Ok(v)
        })
        .await
}

/// Re-sync remote-control processes with the toggles and poll gh now.
#[tauri::command]
#[specta::specta]
pub async fn agents_remote_refresh(state: State<'_, AppState>, agents: State<'_, AgentsState>) -> AppResult<()> {
    agents.remote.sync(&state.db).await?;
    activity::poll_cloud(&state.db, &agents.prs).await
}

/// A claude.ai remote session changed. Carries the session id from a hook,
/// or `poll` after the cloud sessions were polled.
#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "agents://remote-updated")]
pub struct RemoteUpdated(pub String);

pub fn start_poller(app: AppHandle, db: Db, prs: activity::PrCache) {
    let schedule = jobs::Every { first: Duration::ZERO, every: Duration::from_secs(600), needs_network: true };
    jobs::spawn("agents.cloud_sessions", schedule, move || {
        let (app, db, prs) = (app.clone(), db.clone(), prs.clone());
        async move {
            let changed = activity::poll_cloud_changed(&db, &prs).await?;
            if changed {
                use tauri_specta::Event as _;
                let _ = RemoteUpdated("poll".into()).emit(&app);
            }
            Ok(())
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_on_quick_exits_and_resets_after_a_long_run() {
        let quick = Duration::from_secs(2);
        assert_eq!(restart_wait(None, quick), BACKOFF_START);
        assert_eq!(restart_wait(Some(BACKOFF_START), quick), Duration::from_secs(10));
        assert_eq!(restart_wait(Some(Duration::from_secs(200)), quick), BACKOFF_MAX);
        assert_eq!(restart_wait(Some(BACKOFF_MAX), RAN_LONG), BACKOFF_START);
    }
}
