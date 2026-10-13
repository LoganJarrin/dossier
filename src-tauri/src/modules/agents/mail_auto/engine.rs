//! Run the rules over freshly synced mail: plan (pure), log what is skipped,
//! deliver each batch, then tell the owner (event for the notch, a quiet-hours
//! aware notification). One evaluation at a time, so the 30-minute sync and
//! the 5-minute quick check never send the same email twice.


use chrono::Utc;
use tauri::{AppHandle, Manager};
use tauri_specta::Event as _;

use super::matcher::{self, Batch, Plan};
use super::message;
use super::routing::{self, Routing};
use super::sentry_api;
use super::model::{AutomationFired, AutomationKind};
use super::store::{self, LogEntry};
use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::quiet::NotifyKind;
use crate::modules::agents::model::Thread;
use crate::core::notify::notify;
use crate::modules::agents::inbox::{self, Delivery, Kind, Message, Standing};
use crate::modules::agents::store as agents_store;
use crate::modules::agents::AgentsState;
use crate::modules::integrations::mail::model::MailRow;


/// Evaluate `rows` against the enabled rules. Returns how many messages were sent.
pub async fn process(app: &AppHandle, db: &Db, rows: Vec<MailRow>) -> AppResult<usize> {
    if rows.is_empty() {
        return Ok(0);
    }
    crate::core::jobs::guarded("agents.mail_rules", crate::core::jobs::Mode::Wait, process_once(app, db, rows)).await.map(Option::unwrap_or_default)
}

async fn process_once(app: &AppHandle, db: &Db, rows: Vec<MailRow>) -> AppResult<usize> {
    let ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
    let (rules, handled, recent) = db
        .call(move |c| Ok((store::enabled_rules(c)?, store::handled(c, &ids)?, store::recent_keys(c)?)))
        .await?;
    if rules.is_empty() {
        return Ok(0);
    }
    let routing = routing_for(db, &rules, &rows, &handled).await?;
    let Plan { batches, skips } = matcher::plan(&rules, &rows, &handled, &recent, &routing, Utc::now());
    let bodies = routing.bodies;
    if !skips.is_empty() {
        db.call(move |c| {
            for s in &skips {
                let entry = LogEntry {
                    rule_id: s.rule_id,
                    account: &s.account,
                    message_id: &s.message_id,
                    key: &s.key,
                    status: s.status,
                    thread_id: None,
                    subject: &s.subject,
                };
                store::log(c, &entry)?;
            }
            store::prune(c).map(|_| ())
        })
        .await?;
    }
    if batches.is_empty() {
        return Ok(0);
    }
    if app.try_state::<AgentsState>().is_none() {
        return Err(AppError::Internal("agents are not running yet".into()));
    }
    let mut sent = 0;
    for batch in batches {
        let name = batch.rule.name.clone();
        match send_batch(app, db, batch, &bodies).await {
            Ok(true) => sent += 1,
            Ok(false) => {}
            Err(e) => log::warn!("mail automation “{name}” failed: {e}"),
        }
    }
    Ok(sent)
}

/// Digest emails read per evaluation to find their projects.
const MAX_BODIES: usize = 10;

/// The repositories' projects, plus the body of each email whose subject
/// names no project. A body that cannot be read just routes on the snippet.
async fn routing_for(
    db: &Db,
    rules: &[super::model::Rule],
    rows: &[MailRow],
    handled: &std::collections::HashSet<(i64, String, String)>,
) -> AppResult<Routing> {
    let repos = routing::repo_index(db).await?;
    let mut bodies = std::collections::HashMap::new();
    for (account, id) in matcher::needs_body(rules, rows, handled, Utc::now(), MAX_BODIES) {
        match crate::modules::integrations::mail::remote::fetch_text(db, &account, &id).await {
            Ok(text) => {
                bodies.insert(id, text);
            }
            Err(e) => log::info!("mail automations: could not read message {id} for routing: {e}"),
        }
    }
    Ok(Routing { repos, bodies })
}

async fn send_batch(
    app: &AppHandle,
    db: &Db,
    batch: Batch,
    bodies: &std::collections::HashMap<String, String>,
) -> AppResult<bool> {
    let (rule_id, repo_id) = (batch.rule.id, batch.repo_id);
    let repo = db.call(move |c| agents_store::get_repo(c, repo_id)).await?;
    let header = message::header(batch.rule.kind, &batch.rule.name, &repo.name, &batch.items);
    let details = match batch.rule.kind {
        AutomationKind::Sentry => sentry_api::details(&batch.items, bodies).await,
        AutomationKind::Vercel | AutomationKind::Generic => None,
    };
    let text = message::compose_with(batch.rule.kind, &batch.rule.name, &repo.name, &batch.items, details.as_deref());
    let to = Standing { kind: Kind::Mail, owner_id: rule_id, repo_id, title: &batch.rule.thread_title, model: batch.rule.model };
    let outcome = match inbox::deliver(app, db, &to, Message::new(text)).await {
        Ok(o) => o,
        Err(e) => {
            let msg = e.to_string();
            db.call(move |c| store::set_outcome(c, rule_id, Some(&msg))).await?;
            return Err(e);
        }
    };
    let Some(thread) = outcome.thread().cloned() else {
        if let Delivery::Deferred(why) = &outcome {
            log::info!("mail automation “{}” waits: {why}", batch.rule.name);
        }
        return Ok(false);
    };
    let (tid, items) = (thread.id.clone(), batch.items.clone());
    db.call(move |c| {
        for item in &items {
            let entry = LogEntry {
                rule_id,
                account: &item.mail.account,
                message_id: &item.mail.id,
                key: &item.key,
                status: "sent",
                thread_id: Some(&tid),
                subject: &item.mail.subject,
            };
            store::log(c, &entry)?;
        }
        store::set_outcome(c, rule_id, None)
    })
    .await?;
    announce(app, &batch, &repo.name, &thread, &header);
    Ok(true)
}

/// The notch flash (`agents://automation`) and a notification.
fn announce(app: &AppHandle, batch: &Batch, repo_name: &str, thread: &Thread, header: &str) {
    let summary = message::summary(header);
    let fired = AutomationFired {
        rule_id: batch.rule.id,
        rule_name: batch.rule.name.clone(),
        repo_name: repo_name.to_string(),
        thread_id: thread.id.clone(),
        thread_title: thread.title.clone(),
        summary: summary.clone(),
    };
    if let Err(e) = fired.emit(app) {
        log::warn!("mail automation event failed: {e}");
    }
    notify(app, NotifyKind::AgentUpdate, &format!("Sent to {}", thread.title), &summary);
}
