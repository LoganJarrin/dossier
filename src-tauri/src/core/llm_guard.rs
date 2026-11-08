//! Generating cached model text: one generation per task at a time, and a
//! pause after a failure so a broken key or an empty answer doesn't call the
//! model again on every page load.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use super::error::AppResult;
use super::llm::{self, LlmOptions};

pub const PAUSE: Duration = Duration::from_secs(30 * 60);

static FAILED: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static FLIGHTS: LazyLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn cooling(key: &str, now: Instant) -> bool {
    FAILED.lock().ok().and_then(|m| m.get(key).copied()).is_some_and(|at| now.duration_since(at) < PAUSE)
}

fn record(key: &str, ok: bool, now: Instant) {
    if let Ok(mut m) = FAILED.lock() {
        if ok {
            m.remove(key);
        } else {
            m.insert(key.to_string(), now);
        }
    }
}

/// Hold this while checking a cache and generating, so a second caller waits
/// and then finds the first caller's result in the cache.
pub async fn one_at_a_time(task: &str) -> tokio::sync::OwnedMutexGuard<()> {
    let lock = FLIGHTS.lock().map(|mut m| m.entry(task.to_string()).or_default().clone()).unwrap_or_default();
    lock.lock_owned().await
}

/// Complete and `clean` the answer for `key`. `None` while `key` is pausing
/// after a failure (unless `force`) or when the cleaned answer is empty.
pub async fn complete(
    key: &str,
    force: bool,
    system: &str,
    user: &str,
    opts: &LlmOptions,
    clean: impl Fn(&str) -> String,
) -> AppResult<Option<String>> {
    if !force && cooling(key, Instant::now()) {
        return Ok(None);
    }
    let text = llm::complete(system, user, opts).await.map(|t| clean(&t));
    let ok = text.as_ref().is_ok_and(|t| !t.is_empty());
    record(key, ok, Instant::now());
    Ok(Some(text?).filter(|t| !t.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_pauses_for_a_while() {
        let now = Instant::now();
        assert!(!cooling("test.retry", now));
        record("test.retry", false, now);
        assert!(cooling("test.retry", now + Duration::from_secs(60)));
        assert!(!cooling("test.retry", now + PAUSE + Duration::from_secs(1)));
        record("test.retry", true, now);
        assert!(!cooling("test.retry", now));
    }
}
