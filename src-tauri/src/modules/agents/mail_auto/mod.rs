//! Mail automations: when a matching email (Sentry, Vercel, or any sender)
//! arrives in a connected Gmail account, Dossier sends it to a long-lived
//! agent thread in the rule's repository, so an agent investigates without the
//! owner copying anything.
//!
//! Layout: `extract` (pure Sentry / Vercel facts and dedupe keys), `matcher`
//! (pure: rules × mail → batches, duplicates, unmapped), `routing` (which
//! repository an email belongs to, from the projects each repository
//! declares), `message` (pure: the prompt), `sentry_trace` (pure: issues to look up and stack traces as text), `sentry_api` (read-only Sentry lookups with the keychain token), `store` (rules, trigger log, presets), `engine` (one evaluation at a time + `agents://automation`), `check` (the
//! 5-minute quick Gmail check), `preview` (dry run) and `commands`.
//!
//! Hook points: integrations' mail sync calls `integrations::mail::hooks::fire`
//! after storing each account's mail; `setup` registers the callback.

pub mod check;
pub mod commands;
pub mod engine;
pub mod extract;
pub mod matcher;
pub mod message;
pub mod model;
pub mod preview;
pub mod routing;
pub mod sentry_api;
pub mod sentry_trace;
pub mod schema;
pub mod store;

use std::sync::Arc;

use tauri::AppHandle;

use crate::core::db::Db;
use crate::modules::integrations::mail::model::MailRow;
use crate::modules::integrations::mail::hooks;

/// Seed the presets, listen to mail syncs and start the quick check. Called
/// from agents setup after the known repositories are seeded.
pub async fn setup(app: AppHandle, db: Db) {
    let personal = crate::core::personal::get();
    match db.call(move |c| store::seed_presets(c, &personal.mail_presets, personal.owner.email.as_deref())).await {
        Ok(n) if n > 0 => log::info!("mail automations: seeded {n} preset(s)"),
        Ok(_) => {}
        Err(e) => log::warn!("mail automations: seeding presets failed: {e}"),
    }
    let (app2, db2) = (app.clone(), db.clone());
    let hook: hooks::MailHook = Arc::new(move |_account: &str, rows: &[MailRow]| {
        let (app, db, rows) = (app2.clone(), db2.clone(), rows.to_vec());
        tauri::async_runtime::spawn(async move {
            if let Err(e) = engine::process(&app, &db, rows).await {
                log::warn!("mail automations after sync: {e}");
            }
        });
    });
    hooks::register(hook);
    crate::modules::integrations::accounts::hooks::on_account_removed("mail automations", Arc::new(store::forget_account));
    check::start(app, db);
}
