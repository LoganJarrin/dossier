//! Background jobs: a named job never overlaps itself, its last outcome is
//! kept for Settings, and its schedule (network-aware or not) is declared in
//! one call instead of a hand-written loop.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use serde::Serialize;

use super::error::AppResult;
use super::net;
use super::time::now_utc;

#[derive(Debug, Clone, Default, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct JobStatus {
    pub kind: String,
    pub running: bool,
    pub last_run: Option<String>,
    pub last_ok: Option<String>,
    pub error: Option<String>,
}

static LOCKS: LazyLock<Mutex<HashMap<&'static str, Arc<tokio::sync::Mutex<()>>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static STATUS: LazyLock<Mutex<HashMap<&'static str, JobStatus>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// The status of each named job, in the order given; never-run jobs read as idle.
pub fn statuses(names: &[&str]) -> Vec<JobStatus> {
    let map = STATUS.lock().map(|m| m.clone()).unwrap_or_default();
    names.iter().map(|k| map.get(k).cloned().unwrap_or(JobStatus { kind: k.to_string(), ..Default::default() })).collect()
}

pub fn is_running(name: &str) -> bool {
    STATUS.lock().ok().and_then(|m| m.get(name).map(|s| s.running)).unwrap_or(false)
}

fn update_status(name: &'static str, f: impl FnOnce(&mut JobStatus)) {
    if let Ok(mut map) = STATUS.lock() {
        f(map.entry(name).or_insert_with(|| JobStatus { kind: name.to_string(), ..Default::default() }));
    }
}

/// What to do when the job is already running.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Wait for it, then run (someone asked for this run).
    Wait,
    /// Don't run (a scheduled tick; the running one covers it).
    Skip,
}

/// Run `fut` as job `name`, recording its outcome. `None` when skipped.
pub async fn guarded<T>(name: &'static str, mode: Mode, fut: impl Future<Output = AppResult<T>>) -> AppResult<Option<T>> {
    let lock = LOCKS.lock().map(|mut m| m.entry(name).or_default().clone()).unwrap_or_default();
    let _guard = match mode {
        Mode::Wait => lock.lock_owned().await,
        Mode::Skip => match lock.try_lock_owned() {
            Ok(g) => g,
            Err(_) => return Ok(None),
        },
    };
    update_status(name, |s| s.running = true);
    let mark = Running(name);
    let res = fut.await;
    std::mem::forget(mark);
    let now = now_utc();
    update_status(name, |s| {
        s.running = false;
        s.last_run = Some(now.clone());
        match &res {
            Ok(_) => {
                s.last_ok = Some(now);
                s.error = None;
            }
            Err(e) => s.error = Some(e.to_string()),
        }
    });
    res.map(Some)
}

/// Clears `running` if a job unwinds before `guarded` records its outcome.
struct Running(&'static str);

impl Drop for Running {
    fn drop(&mut self) {
        update_status(self.0, |s| {
            s.running = false;
            s.error = Some("the job stopped unexpectedly".into());
        });
    }
}

/// How a job is scheduled.
#[derive(Clone, Copy, Debug)]
pub struct Every {
    /// Wait before the first run.
    pub first: Duration,
    pub every: Duration,
    /// Only run while online, retrying soon after the network comes back
    /// (`core::net::run_every`). Local jobs run on the clock regardless.
    pub needs_network: bool,
}

/// Run job `name` on `schedule` forever, skipping a tick while it is still
/// running. `job` logs its own detail; errors are kept in the job status.
pub fn spawn<F, Fut, T>(name: &'static str, schedule: Every, job: F)
where
    F: FnMut() -> Fut + Send + 'static,
    Fut: Future<Output = AppResult<T>> + Send,
    T: Send,
{
    spawn_when(name, schedule, || std::future::ready(AppResult::<bool>::Ok(true)), job);
}

/// `spawn` for a job with a cheap local "anything to do?" check. `ready` runs
/// first each tick (before the network probe); when it says no, the tick is
/// skipped without touching the job status. A failing check lets the job run.
pub fn spawn_when<R, RFut, F, Fut, T>(name: &'static str, schedule: Every, mut ready: R, mut job: F)
where
    R: FnMut() -> RFut + Send + 'static,
    RFut: Future<Output = AppResult<bool>> + Send,
    F: FnMut() -> Fut + Send + 'static,
    Fut: Future<Output = AppResult<T>> + Send,
    T: Send,
{
    tauri::async_runtime::spawn(async move {
        if schedule.needs_network {
            let gate = || {
                let fut = ready();
                async move { gate_open(name, fut.await) }
            };
            net::run_every_when(schedule.first, schedule.every, gate, || {
                let fut = job();
                async move {
                    let res = guarded(name, Mode::Skip, fut).await;
                    if let Err(e) = &res {
                        log::warn!("{name}: {e}");
                    }
                    net::tick_of(&res)
                }
            })
            .await;
        } else {
            tokio::time::sleep(schedule.first).await;
            loop {
                if gate_open(name, ready().await) {
                    if let Err(e) = guarded(name, Mode::Skip, job()).await {
                        log::warn!("{name}: {e}");
                    }
                }
                tokio::time::sleep(schedule.every).await;
            }
        }
    });
}

fn gate_open(name: &str, ready: AppResult<bool>) -> bool {
    ready.unwrap_or_else(|e| {
        log::warn!("{name}: checking for work failed: {e}");
        true
    })
}

/// A job asked for by events. Requests within `delay` collapse into one run;
/// pair the job with [`guarded`] in [`Mode::Wait`] so a request during a run
/// queues exactly one more after it.
pub struct Debounced {
    pending: std::sync::atomic::AtomicBool,
    delay: Duration,
}

impl Debounced {
    pub const fn new(delay: Duration) -> Self {
        Self { pending: std::sync::atomic::AtomicBool::new(false), delay }
    }

    pub fn request<F, Fut>(&'static self, job: F)
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send,
    {
        use std::sync::atomic::Ordering;
        if self.pending.swap(true, Ordering::SeqCst) {
            return;
        }
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(self.delay).await;
            self.pending.store(false, Ordering::SeqCst);
            job().await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::error::AppError;

    #[tokio::test]
    async fn skips_overlap_and_records_outcomes() {
        let lock = guarded("test.job", Mode::Wait, async {
            assert_eq!(guarded("test.job", Mode::Skip, async { Ok(1) }).await.unwrap(), None);
            assert!(is_running("test.job"));
            Ok(2)
        });
        assert_eq!(lock.await.unwrap(), Some(2));
        let s = &statuses(&["test.job"])[0];
        assert!(!s.running && s.last_ok.is_some() && s.error.is_none());
        let failed: AppResult<Option<()>> = guarded("test.job", Mode::Wait, async { Err(AppError::invalid("nope")) }).await;
        assert!(failed.is_err());
        assert!(statuses(&["test.job"])[0].error.as_deref().is_some_and(|e| e.contains("nope")));
        assert!(!statuses(&["never.ran"])[0].running);
    }
}
