//! After-sync hooks. Another module (the agents' mail automations) registers
//! a callback that sees each account's freshly synced, filed mail, so
//! integrations never depends on who listens. Callbacks must return quickly
//! (spawn their own work); a panic in one is not caught here.

use std::sync::{Arc, LazyLock, RwLock};

use crate::modules::integrations::mail::model::MailRow;

/// `(account, rows)` after the account's mail was stored.
pub type MailHook = Arc<dyn Fn(&str, &[MailRow]) + Send + Sync>;

static HOOKS: LazyLock<RwLock<Vec<MailHook>>> = LazyLock::new(|| RwLock::new(Vec::new()));

pub fn register(hook: MailHook) {
    match HOOKS.write() {
        Ok(mut hooks) => hooks.push(hook),
        Err(_) => log::warn!("mail hooks: lock poisoned, hook not registered"),
    }
}

/// Call every registered hook with one account's synced mail.
pub fn fire(account: &str, rows: &[MailRow]) {
    let hooks: Vec<MailHook> = HOOKS.read().map(|h| h.clone()).unwrap_or_default();
    for hook in hooks {
        hook(account, rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn registered_hooks_see_each_sync() {
        let seen = Arc::new(AtomicUsize::new(0));
        let s2 = seen.clone();
        register(Arc::new(move |account, rows| {
            if account == "hooks-test@x.com" {
                s2.fetch_add(rows.len(), Ordering::SeqCst);
            }
        }));
        fire("hooks-test@x.com", &[MailRow::default(), MailRow::default()]);
        fire("other@x.com", &[MailRow::default()]);
        assert_eq!(seen.load(Ordering::SeqCst), 2);
    }
}
