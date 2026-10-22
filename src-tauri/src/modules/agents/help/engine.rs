//! The help request lifecycle: submit (from the MCP tool), the owner's
//! decision, running approved actions, and sending the outcome back to the
//! thread through `agents::inbox`. A loop retries outcomes the inbox
//! deferred (a paused thread); it sleeps while nothing is undelivered.

use std::time::Duration;

use tauri::{AppHandle, Manager};
use tauri_specta::Event as _;

use super::exec;
use super::message;
use super::model::{Action, HelpEvent, HelpRequest, Status};
use super::policy::{self, AUTO_APPROVE_KEY};
use super::store::{self, Inserted};
use super::validate;
use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::quiet::NotifyKind;
use crate::modules::agents::inbox::{self, Delivery, Message};
use crate::modules::agents::{gh, store as agents_store, AgentsState};

const RETRY_EVERY: Duration = Duration::from_secs(45);

/// Wakes the retry loop when a request finishes; it sleeps while every
/// finished request has been delivered. `notify_one` keeps a permit, so a
/// wake that lands just before the loop parks is not lost.
static RETRY_WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();

fn wake_retry() {
    RETRY_WAKE.notify_one();
}

/// Requests whose outcome is being handed to their thread right now, so the
/// quick path and the retry loop never send the same one twice.
static DELIVERING: std::sync::Mutex<std::collections::BTreeSet<i64>> = std::sync::Mutex::new(std::collections::BTreeSet::new());

/// Holds a request's place in `DELIVERING`; released on drop.
struct Claim(i64);

impl Claim {
    fn take(id: i64) -> Option<Claim> {
        let mut set = DELIVERING.lock().ok()?;
        set.insert(id).then_some(Claim(id))
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        if let Ok(mut set) = DELIVERING.lock() {
            set.remove(&self.0);
        }
    }
}
/// How long an inline (auto-approved) GitHub read may hold the tool call.
const INLINE_LIMIT: Duration = Duration::from_secs(100);
pub const MAX_NOTE: usize = 4000;

fn emit(app: &AppHandle, id: i64, thread_id: &str, status: Status) {
    let ev = HelpEvent { id, thread_id: thread_id.to_string(), status };
    if let Err(e) = ev.emit(app) {
        log::warn!("help request event failed: {e}");
    }
}

/// Handle a `request_help` call from the run `run_id` of `thread_id`.
/// Returns (text for the agent, is_error).
pub async fn submit(app: &AppHandle, db: &Db, run_id: i64, thread_id: &str, args: &serde_json::Value) -> (String, bool) {
    let tid = thread_id.to_string();
    let ctx = db
        .call(move |c| {
            let t = agents_store::get_thread(c, &tid)?;
            let repo = agents_store::get_repo(c, t.repo_id)?;
            Ok((t, gh::repo_slug(repo.remote.as_deref()), crate::core::settings::value(c, AUTO_APPROVE_KEY)))
        })
        .await;
    let (thread, slug, auto_setting) = match ctx {
        Ok(v) => v,
        Err(e) => return (format!("Dossier could not read this thread: {e}"), true),
    };
    let req = match validate::parse_args(args, slug.as_deref()) {
        Ok(r) => r,
        Err(why) => return (why, true),
    };
    let auto = policy::auto_approved(auto_setting.as_ref(), req.action);
    let (tid, r2) = (thread_id.to_string(), req.clone());
    let inserted = match db.call(move |c| store::insert(c, &tid, run_id, &r2, auto)).await {
        Ok(i) => i,
        Err(e) => return (format!("Dossier could not record the request: {e}"), true),
    };
    let id = match inserted {
        Inserted::Limited(why) => return (why, true),
        Inserted::Merged(id) => return (message::merged(id, req.action), false),
        Inserted::New(id) => id,
    };
    emit(app, id, thread_id, if auto { Status::Approved } else { Status::Pending });
    if !auto {
        let body = format!("{}: {}", req.action.as_str().replace('_', " "), req.reason);
        crate::modules::agents::settle::notify_thread(app, db, thread_id, NotifyKind::AgentNeedsYou, &format!("Help request · {}", thread.title), &body).await;
        return (message::sent(id, req.action), false);
    }
    if req.action == Action::GithubRead {
        return inline_read(app, db, id).await;
    }
    spawn_run(app.clone(), db.clone(), id);
    (message::auto_approved(id, req.action), false)
}

/// Auto-approved reads answer within the tool call.
async fn inline_read(app: &AppHandle, db: &Db, id: i64) -> (String, bool) {
    // A task of its own, so a slow read keeps going (and is delivered by the
    // retry loop) when the tool call stops waiting.
    let (a2, d2) = (app.clone(), db.clone());
    let task = tauri::async_runtime::spawn(async move { run_approved(&a2, &d2, id, false).await });
    let finished = matches!(tokio::time::timeout(INLINE_LIMIT, task).await, Ok(Ok(())));
    let req = db.call(move |c| store::get(c, id)).await;
    match req {
        Ok(r) if finished && matches!(r.status, Status::Done | Status::Failed) => {
            let _ = db.call(move |c| store::mark_delivered(c, id)).await;
            let ok = r.status == Status::Done;
            (message::inline_result(id, ok, r.result.as_deref().unwrap_or("")), !ok)
        }
        _ => {
            // Too slow or interrupted: the outcome arrives as a follow-up.
            (message::auto_approved(id, Action::GithubRead), false)
        }
    }
}

fn spawn_run(app: AppHandle, db: Db, id: i64) {
    tauri::async_runtime::spawn(async move {
        run_approved(&app, &db, id, true).await;
    });
}

/// Run an approved request, record the outcome and (when `deliver_after`)
/// send it to the thread.
async fn run_approved(app: &AppHandle, db: &Db, id: i64, deliver_after: bool) {
    let Some(agents) = app.try_state::<AgentsState>() else { return };
    let started = db.call(move |c| store::transition(c, id, Status::Approved, Status::Running, None)).await;
    if !matches!(started, Ok(true)) {
        return;
    }
    let req = match db.call(move |c| store::get(c, id)).await {
        Ok(r) => r,
        Err(e) => return log::warn!("help request #{id}: {e}"),
    };
    emit(app, id, &req.thread_id, Status::Running);
    let (ok, text) = exec::execute(app, db, &agents, &req).await;
    let t2 = text.clone();
    if let Err(e) = db.call(move |c| store::finish(c, id, ok, &t2)).await {
        log::warn!("help request #{id}: recording the outcome failed: {e}");
    }
    // A slow inline read has no `deliver_soon`; the retry loop delivers it.
    wake_retry();
    emit(app, id, &req.thread_id, if ok { Status::Done } else { Status::Failed });
    if !ok {
        crate::modules::agents::settle::notify_thread(app, db, &req.thread_id, NotifyKind::AgentUpdate, &format!("Help request failed · {}", req.thread_title), &text).await;
    }
    if deliver_after {
        deliver_soon(app.clone(), db.clone(), id);
    }
}

fn check_note(note: Option<String>, max: usize) -> AppResult<Option<String>> {
    match note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()) {
        Some(n) if n.chars().count() > max => Err(AppError::invalid(format!("Keep it under {max} characters."))),
        other => Ok(other),
    }
}

async fn load(db: &Db, id: i64) -> AppResult<HelpRequest> {
    db.call(move |c| store::get(c, id)).await
}

fn conflict() -> AppError {
    AppError::Conflict("this request was already handled".into())
}

/// The owner approves an action Dossier runs.
pub async fn approve(app: &AppHandle, db: &Db, id: i64) -> AppResult<HelpRequest> {
    let req = load(db, id).await?;
    if !req.action.executes() {
        return Err(AppError::invalid("answer this request instead of approving it"));
    }
    if !db.call(move |c| store::transition(c, id, Status::Pending, Status::Approved, None)).await? {
        return Err(conflict());
    }
    emit(app, id, &req.thread_id, Status::Approved);
    spawn_run(app.clone(), db.clone(), id);
    load(db, id).await
}

/// The owner declines (any action), with an optional note for the agent.
pub async fn decline(app: &AppHandle, db: &Db, id: i64, note: Option<String>) -> AppResult<HelpRequest> {
    let note = check_note(note, MAX_NOTE)?;
    let req = load(db, id).await?;
    if !db.call(move |c| store::transition(c, id, Status::Pending, Status::Declined, note.as_deref())).await? {
        return Err(conflict());
    }
    emit(app, id, &req.thread_id, Status::Declined);
    wake_retry();
    deliver_soon(app.clone(), db.clone(), id);
    load(db, id).await
}

/// The owner answers a question, or marks a manual step done.
pub async fn answer(app: &AppHandle, db: &Db, id: i64, text: Option<String>) -> AppResult<HelpRequest> {
    let text = check_note(text, MAX_NOTE)?;
    let req = load(db, id).await?;
    let to = match req.action {
        Action::Question if text.is_some() => Status::Answered,
        Action::Question => return Err(AppError::invalid("Type an answer first.")),
        Action::Manual => Status::Done,
        _ => return Err(AppError::invalid("approve or decline this request instead")),
    };
    if !db.call(move |c| store::transition(c, id, Status::Pending, to, text.as_deref())).await? {
        return Err(conflict());
    }
    emit(app, id, &req.thread_id, to);
    wake_retry();
    deliver_soon(app.clone(), db.clone(), id);
    load(db, id).await
}

/// Deliver in the background; anything deferred is picked up by the retry loop.
fn deliver_soon(app: AppHandle, db: Db, id: i64) {
    tauri::async_runtime::spawn(async move {
        deliver_one(&app, &db, id).await;
    });
}

/// Send one finished request's outcome to its thread.
async fn deliver_one(app: &AppHandle, db: &Db, id: i64) {
    let Some(_claim) = Claim::take(id) else { return };
    let Ok(req) = load(db, id).await else { return };
    if req.delivered_at.is_some() || !req.status.is_finished() {
        return;
    }
    let text = message::follow_up(id, req.action, req.status, req.result.as_deref(), req.note.as_deref());
    match inbox::deliver_to(app, db, req.thread_id.clone(), Message::new(text)).await {
        Ok(Delivery::Deferred(why)) => log::info!("help request #{id}: delivery deferred: {why}"),
        Ok(_) => {
            let _ = db.call(move |c| store::mark_delivered(c, id)).await;
            emit(app, id, &req.thread_id, req.status);
        }
        Err(e @ (AppError::NotFound(_) | AppError::Invalid(_))) => {
            // Archived or removed threads cannot take it; do not retry forever.
            log::warn!("help request #{id}: the thread can't take it: {e}");
            let _ = db.call(move |c| store::mark_delivered(c, id)).await;
        }
        Err(e) => log::warn!("help request #{id}: delivery failed, retrying later: {e}"),
    }
}

/// Startup: recover interrupted requests, then retry undelivered outcomes.
pub fn start(app: AppHandle, db: Db) {
    tauri::async_runtime::spawn(async move {
        match db.call(|c| store::recover(c)).await {
            Ok(approved) => approved.into_iter().for_each(|id| spawn_run(app.clone(), db.clone(), id)),
            Err(e) => log::warn!("help requests: recovery failed: {e}"),
        }
        loop {
            // A wake only ends the park; the pass still waits RETRY_EVERY, so an
            // inline read finishing right now is marked delivered before it.
            if matches!(db.call(|c| store::undelivered(c)).await, Ok(ids) if ids.is_empty()) {
                RETRY_WAKE.notified().await;
            }
            tokio::time::sleep(RETRY_EVERY).await;
            match db.call(|c| store::undelivered(c)).await {
                Ok(ids) => {
                    for id in ids {
                        deliver_one(&app, &db, id).await;
                    }
                }
                Err(e) => log::warn!("help requests: listing undelivered failed: {e}"),
            }
        }
    });
}

/// A thread was archived: its pending requests are declined without a message.
pub async fn thread_archived(app: &AppHandle, db: &Db, thread_id: &str) {
    let tid = thread_id.to_string();
    match db.call(move |c| store::decline_for_thread(c, &tid, "The thread was archived.")).await {
        Ok(n) if n > 0 => emit(app, 0, thread_id, Status::Declined),
        Ok(_) => {}
        Err(e) => log::warn!("help requests: declining for an archived thread failed: {e}"),
    }
}
