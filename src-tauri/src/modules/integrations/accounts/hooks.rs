//! Account-removed hooks. Modules that keep rows keyed by a Google account
//! (Study's own calendar, the mail automations, backups to Drive) register a
//! cleanup here at startup, so disconnecting leaves nothing behind and
//! integrations never depends on who listens. Each runs inside the
//! disconnect's database call; a failing one is logged and the rest still run.

use std::sync::{Arc, LazyLock, RwLock};

use rusqlite::Connection;

use crate::core::error::AppResult;

/// `(connection, email)` after the account's own rows were deleted.
pub type AccountRemoved = Arc<dyn Fn(&Connection, &str) -> AppResult<()> + Send + Sync>;

static HOOKS: LazyLock<RwLock<Vec<(&'static str, AccountRemoved)>>> = LazyLock::new(|| RwLock::new(Vec::new()));

/// Register `hook` under `owner` (a module name, for the log).
pub fn on_account_removed(owner: &'static str, hook: AccountRemoved) {
    match HOOKS.write() {
        Ok(mut hooks) => hooks.push((owner, hook)),
        Err(_) => log::warn!("account hooks: lock poisoned, {owner} not registered"),
    }
}

pub(super) fn fire_removed(c: &Connection, email: &str) {
    let hooks: Vec<(&'static str, AccountRemoved)> = HOOKS.read().map(|h| h.clone()).unwrap_or_default();
    for (owner, hook) in hooks {
        if let Err(e) = hook(c, email) {
            log::warn!("account removed: {owner} cleanup failed: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::error::AppError;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn every_hook_runs_even_after_one_fails() {
        let seen = Arc::new(AtomicUsize::new(0));
        let s2 = seen.clone();
        on_account_removed("test-failing", Arc::new(|_, email| {
            if email == "hooks-removed@x.com" {
                return Err(AppError::Internal("boom".into()));
            }
            Ok(())
        }));
        on_account_removed("test-counting", Arc::new(move |_, email| {
            if email == "hooks-removed@x.com" {
                s2.fetch_add(1, Ordering::SeqCst);
            }
            Ok(())
        }));
        let c = rusqlite::Connection::open_in_memory().unwrap();
        fire_removed(&c, "hooks-removed@x.com");
        fire_removed(&c, "other@x.com");
        assert_eq!(seen.load(Ordering::SeqCst), 1);
    }
}
