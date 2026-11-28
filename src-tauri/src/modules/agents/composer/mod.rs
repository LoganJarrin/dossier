//! The thread composer's own commands: sending with attachments, steering
//! a live run or queueing for the next one, the queue itself (list, edit,
//! remove, send now), `/clear` (a new Claude session for the next run) and
//! the `/` menu of the repo's Claude commands and skills.

pub mod attachments;
pub mod queue;
pub mod slash;

use std::path::Path;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

use super::driver::{DriverMsg, UserInput};
use super::lifecycle;
use super::model::Thread;
use super::permission_answers;
use super::queries;
use super::state::RunState;
use super::store;
use super::supervisor::Supervisor;
use super::threads;
use super::AgentsState;

use attachments::AttachmentInput;
use queue::{QueuedKind, QueuedMessage};
use slash::SlashCommand;

/// What the thread composer sends.
#[derive(Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ComposerSend {
    pub prompt: String,
    #[serde(default)]
    pub attachments: Vec<AttachmentInput>,
    /// Hold it for the next run instead of steering the live one.
    #[serde(default)]
    pub queue: bool,
}

/// Where a composer message went.
#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ComposerSent {
    pub thread: Thread,
    /// Held for the next run (shown above the composer) rather than sent.
    pub queued: bool,
}

async fn open_thread(db: &Db, thread_id: &str) -> AppResult<Thread> {
    let tid = thread_id.to_string();
    let thread = db.call(move |c| store::get_thread(c, &tid)).await?;
    if thread.archived {
        return Err(AppError::invalid("unarchive the thread first"));
    }
    Ok(thread)
}

async fn get_thread(db: &Db, thread_id: &str) -> AppResult<Thread> {
    let tid = thread_id.to_string();
    db.call(move |c| store::get_thread(c, &tid)).await
}

async fn hold(app: &AppHandle, db: &Db, thread_id: &str, input: UserInput) -> AppResult<()> {
    let tid = thread_id.to_string();
    db.call(move |c| queue::hold_sync(c, &tid, &input)).await?;
    queue::emit_changed(app, thread_id);
    Ok(())
}

/// Steer the live run, else queue a run; a thread with a run already
/// waiting or paused holds the message for after it. True when held.
async fn deliver(app: &AppHandle, db: &Db, sup: &Supervisor, thread_id: &str, input: UserInput) -> AppResult<bool> {
    match threads::send_follow_up_with(app, db, sup, thread_id.to_string(), input.clone()).await {
        Ok(_) => Ok(false),
        Err(AppError::Conflict(_)) => hold(app, db, thread_id, input).await.map(|_| true),
        Err(e) => Err(e),
    }
}

/// The thread composer's send. With `queue` and a live run the message is
/// held for the next run. Otherwise plain text answers a waiting permission
/// prompt (as `agents_thread_reply` does), and anything else steers the live
/// run or queues a run. Attachments are written into the worktree first:
/// images go as image blocks, other files by path in the prompt.
#[tauri::command]
#[specta::specta]
pub async fn agents_composer_send(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String, input: ComposerSend) -> AppResult<ComposerSent> {
    let (app, db, sup) = (&agents.app, &state.db, &agents.supervisor);
    threads::check_prompt(&input.prompt)?;
    let thread = open_thread(db, &thread_id).await?;
    let checked = attachments::check(&input.attachments)?;
    if !input.queue {
        if checked.is_empty() {
            if permission_answers::answer_pending_with_reply(app, db, sup, &thread_id, &input.prompt).await? {
                return Ok(ComposerSent { thread: get_thread(db, &thread_id).await?, queued: false });
            }
        } else {
            let tid = thread_id.clone();
            if !db.call(move |c| lifecycle::pending_permissions(c, &tid)).await?.is_empty() {
                return Err(AppError::invalid("answer the waiting request before sending attachments, or queue them (⌘⇧↵)"));
            }
        }
    }
    let staged = attachments::stage_checked(Path::new(&thread.worktree_path), checked).await?;
    let text = attachments::with_file_list(&input.prompt, &staged.files);
    threads::check_prompt(&text)?;
    let message = UserInput { text, images: staged.images };
    let queued = if input.queue && sup.live_run(&thread_id).is_some() {
        hold(app, db, &thread_id, message).await?;
        true
    } else {
        deliver(app, db, sup, &thread_id, message).await?
    };
    Ok(ComposerSent { thread: get_thread(db, &thread_id).await?, queued })
}

/// Follow-ups waiting for the thread's next run: queued runs that haven't
/// started, then messages held while a run was live. Steered messages went
/// straight to the agent and are not listed.
#[tauri::command]
#[specta::specta]
pub async fn agents_queue_list(state: State<'_, AppState>, thread_id: String) -> AppResult<Vec<QueuedMessage>> {
    state.db.read(move |c| queue::list_sync(c, &thread_id)).await
}

/// Change a waiting follow-up's text. A queued run can be edited only until it starts.
#[tauri::command]
#[specta::specta]
pub async fn agents_queue_edit(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String, kind: QueuedKind, id: i64, text: String) -> AppResult<()> {
    threads::check_prompt(&text)?;
    match kind {
        QueuedKind::Held => {
            let tid = thread_id.clone();
            state.db.call(move |c| queue::edit_held_sync(c, &tid, id, &text)).await?;
            queue::emit_changed(&agents.app, &thread_id);
            Ok(())
        }
        QueuedKind::Run => lifecycle::edit_queued(&agents.app, &state.db, thread_id, id, text).await,
    }
}

/// Drop a waiting follow-up; a queued run is cancelled.
#[tauri::command]
#[specta::specta]
pub async fn agents_queue_remove(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String, kind: QueuedKind, id: i64) -> AppResult<()> {
    match kind {
        QueuedKind::Held => {
            let tid = thread_id.clone();
            state.db.call(move |c| queue::take_held_sync(c, &tid, id)).await?;
            queue::emit_changed(&agents.app, &thread_id);
            Ok(())
        }
        QueuedKind::Run => lifecycle::cancel_queued(&agents.app, &state.db, thread_id, id).await,
    }
}

/// Send a held message now: into the live run (Claude reads it at its next
/// step), else as a new run, else added to a run already waiting. It leaves
/// the queue first and is put back if it could not go anywhere, so it is
/// never delivered twice.
#[tauri::command]
#[specta::specta]
pub async fn agents_queue_send_now(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String, id: i64) -> AppResult<Thread> {
    let (app, db, sup) = (&agents.app, &state.db, &agents.supervisor);
    open_thread(db, &thread_id).await?;
    let tid = thread_id.clone();
    let msg = db.call(move |c| queue::take_held_sync(c, &tid, id)).await?;
    queue::emit_changed(app, &thread_id);
    match send_now(app, db, sup, &thread_id, &msg).await {
        Ok(thread) => Ok(thread),
        Err(e) => {
            let tid = thread_id.clone();
            if let Err(re) = db.call(move |c| queue::restore_sync(c, &tid, &msg)).await {
                log::warn!("agents: a queued message on {thread_id} could not be put back: {re}");
            }
            queue::emit_changed(app, &thread_id);
            Err(e)
        }
    }
}

async fn send_now(app: &AppHandle, db: &Db, sup: &Supervisor, thread_id: &str, msg: &QueuedMessage) -> AppResult<Thread> {
    let input = UserInput { text: msg.text.clone(), images: msg.images.clone() };
    if sup.live_run(thread_id).is_some() && sup.send(thread_id, DriverMsg::User(input.clone())) {
        return get_thread(db, thread_id).await;
    }
    match threads::send_follow_up_with(app, db, sup, thread_id.to_string(), input).await {
        Err(AppError::Conflict(why)) => {
            let tid = thread_id.to_string();
            let pending = db.call(move |c| queries::pending_run(c, &tid)).await?;
            match pending {
                Some(p) if p.state == RunState::Queued && msg.images.is_empty() => {
                    lifecycle::append(app, db, p.id, msg.text.clone()).await?.ok_or(AppError::Conflict(why))
                }
                _ => Err(AppError::Conflict(why)),
            }
        }
        other => other,
    }
}

/// `/clear`: the thread's next run starts a new Claude session instead of
/// resuming; the transcript marks where it began.
#[tauri::command]
#[specta::specta]
pub async fn agents_thread_clear(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String) -> AppResult<Thread> {
    open_thread(&state.db, &thread_id).await?;
    lifecycle::clear_session(&agents.app, &state.db, thread_id).await
}

/// The repo's Claude Code commands and skills, read from the thread's worktree.
#[tauri::command]
#[specta::specta]
pub async fn agents_slash_commands(state: State<'_, AppState>, thread_id: String) -> AppResult<Vec<SlashCommand>> {
    let thread = state.db.read(move |c| store::get_thread(c, &thread_id)).await?;
    tokio::task::spawn_blocking(move || slash::list_in(Path::new(&thread.worktree_path)))
        .await
        .map_err(|e| AppError::Internal(format!("reading commands failed: {e}")))?
}
