//! Network-aware background loops. While the machine is offline a loop
//! re-probes about every 30 seconds and runs its job as soon as the network is
//! back, instead of sleeping its full interval. A run that failed because the
//! network dropped mid-run is retried the same way, a few times, before the
//! loop falls back to its normal interval (so a service that is down for
//! reasons of its own is not hammered every 30 seconds).

use std::future::Future;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::core::error::{AppError, AppResult};

/// How often an offline loop probes the network again.
pub const OFFLINE_RETRY: Duration = Duration::from_secs(30);
/// Quick retries after network failures before waiting the full interval.
pub const MAX_QUICK_RETRIES: u32 = 4;

/// What one tick of a loop came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    /// The job ran (or had nothing to do) while online, success or not.
    Done,
    /// The network probe failed, so the job did not run.
    Offline,
    /// The job ran but failed because the network went away.
    NetworkFailed,
}

/// How long to sleep after `tick`, and the new count of quick retries in a row.
pub fn next_wait(tick: Tick, every: Duration, quick_retries: u32) -> (Duration, u32) {
    match tick {
        Tick::Done => (every, 0),
        Tick::Offline => (OFFLINE_RETRY.min(every), quick_retries),
        Tick::NetworkFailed if quick_retries < MAX_QUICK_RETRIES => (OFFLINE_RETRY.min(every), quick_retries + 1),
        Tick::NetworkFailed => (every, 0),
    }
}

/// Error text that means "the network went away", from reqwest (connect,
/// DNS, timeouts), Dossier's own wording ("X is unreachable", "GitHub could
/// not be reached") and the gh / git CLIs.
pub fn is_network_error(message: &str) -> bool {
    const NEEDLES: &[&str] = &[
        "is unreachable",
        "could not be reached",
        "error sending request",
        "error connecting",
        "could not resolve host",
        "dns error",
        "failed to lookup address",
        "tcp connect error",
        "connection refused",
        "connection reset",
        "network is unreachable",
        "network is down",
        "operation timed out",
        "i/o timeout",
        "timed out",
    ];
    let lower = message.to_lowercase();
    NEEDLES.iter().any(|n| lower.contains(n))
}

pub fn is_network_app_error(e: &AppError) -> bool {
    match e {
        AppError::Http(h) => h.is_connect() || h.is_timeout() || is_network_error(&h.to_string()),
        other => is_network_error(&other.to_string()),
    }
}

/// The tick for a job's result: network failures retry soon, anything else
/// (success or an ordinary error) waits the normal interval.
pub fn tick_of<T>(res: &AppResult<T>) -> Tick {
    match res {
        Err(e) if is_network_app_error(e) => Tick::NetworkFailed,
        _ => Tick::Done,
    }
}

/// Pseudo-random jitter up to `max_secs` without pulling in a RNG crate.
pub fn jitter(max_secs: u64) -> Duration {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    Duration::from_secs(u64::from(nanos) % max_secs.max(1))
}

/// How long every loop trusts a probe that reached the network.
pub const PROBE_OK_TTL: Duration = Duration::from_secs(60);
/// How long a failed probe is trusted: shorter than `OFFLINE_RETRY`, so loops
/// probing at the same moment share it but each offline re-probe is a real one.
pub const PROBE_FAIL_TTL: Duration = Duration::from_secs(20);

/// The last probe, shared by every loop: when it ran and whether it got through.
static PROBE: Mutex<Option<(Instant, bool)>> = Mutex::new(None);

/// The cached probe result, if `probe` is still fresh at `now`.
pub fn cached_probe(probe: Option<(Instant, bool)>, now: Instant) -> Option<bool> {
    let (at, ok) = probe?;
    let ttl = if ok { PROBE_OK_TTL } else { PROBE_FAIL_TTL };
    (now.saturating_duration_since(at) < ttl).then_some(ok)
}

/// Drop the cached probe (a job just failed on the network, so "online" is stale).
pub fn forget_probe() {
    if let Ok(mut p) = PROBE.lock() {
        *p = None;
    }
}

/// Cheap reachability probe, cached for every loop (`PROBE_OK_TTL`,
/// `PROBE_FAIL_TTL`); `run_every` skips ticks while it fails.
pub async fn online() -> bool {
    let last = PROBE.lock().ok().and_then(|p| *p);
    if let Some(ok) = cached_probe(last, Instant::now()) {
        return ok;
    }
    let probe = tokio::net::TcpStream::connect(("1.1.1.1", 443));
    let ok = matches!(tokio::time::timeout(Duration::from_secs(3), probe).await, Ok(Ok(_)));
    if let Ok(mut p) = PROBE.lock() {
        *p = Some((Instant::now(), ok));
    }
    ok
}

/// Sleep `first`, then run `job` forever: only while online, then wait its
/// interval, or about 30 seconds while offline or after a network failure.
pub async fn run_every<F, Fut>(first: Duration, every: Duration, job: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Tick>,
{
    run_every_when(first, every, || std::future::ready(true), job).await;
}

/// `run_every` for a job with a cheap local check: `ready` runs first each
/// tick, and when it says there is nothing to do the network is not probed
/// and the loop waits its normal interval.
pub async fn run_every_when<R, RFut, F, Fut>(first: Duration, every: Duration, mut ready: R, mut job: F)
where
    R: FnMut() -> RFut,
    RFut: Future<Output = bool>,
    F: FnMut() -> Fut,
    Fut: Future<Output = Tick>,
{
    tokio::time::sleep(first + jitter(30)).await;
    let mut quick = 0;
    loop {
        let tick = if !ready().await {
            Tick::Done
        } else if online().await {
            job().await
        } else {
            Tick::Offline
        };
        if tick == Tick::NetworkFailed {
            forget_probe();
        }
        let (wait, next_quick) = next_wait(tick, every, quick);
        quick = next_quick;
        let spread = if wait == every { jitter(every.as_secs() / 10) } else { jitter(5) };
        tokio::time::sleep(wait + spread).await;
    }
}

#[cfg(test)]
#[path = "net_tests.rs"]
mod tests;
