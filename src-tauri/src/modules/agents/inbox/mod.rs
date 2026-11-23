//! One way for automation sources (mail rules, the CI watch, the Dependabot
//! check, help requests) to hand a message to an agent thread, through the
//! normal agents APIs so the queue, usage guard, concurrency cap and
//! worktrees all apply.
//!
//! The rule is the same for every source: a live agent gets the message now
//! (or, if its process is winding down, as the next run); a run still
//! waiting in the queue gets it appended; otherwise it is queued as a new run
//! that resumes the session. It is deferred, never dropped, while the thread
//! is paused (usage limit or restart) or its waiting prompt is already long:
//! the source keeps it and offers it again on its next pass. A standing
//! thread that was archived or removed is replaced by a new one. Scheduled
//! prompts with a new thread per run use `start_fresh`, which keeps no
//! standing row.

mod standing;
#[cfg(test)]
mod tests;

use tauri::{AppHandle, Manager};

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};

use super::model::Thread;
use super::routing::ModelChoice;
use super::state::RunState;
use super::supervisor::Supervisor;
use super::threads::{self, StartInput};
use super::{lifecycle, queries, AgentsState};

pub use standing::{forget, is_standing_sql, standing, threads_of, Kind, STANDING_THREADS_018};

/// A queued prompt is not grown past this (the CLI prompt limit is 60k).
const MAX_QUEUED_PROMPT: i64 = 50_000;
/// Automation threads edit files without asking; anything else still asks.
const PERMISSION_MODE: &str = "auto";

/// The long-lived thread a source keeps per repository (and per mail rule).
pub struct Standing<'a> {
    pub kind: Kind,
    /// The mail rule; 0 for sources with one thread per repository.
    pub owner_id: i64,
    pub repo_id: i64,
    /// Title and model for a new thread.
    pub title: &'a str,
    pub model: ModelChoice,
}

/// How a new thread is started when a delivery has to start one. The
/// default is what automation sources use.
#[derive(Debug, Clone, Default)]
pub struct NewThreadOpts {
    /// One of `state::PERMISSION_MODES`; None for [`PERMISSION_MODE`].
    pub permission_mode: Option<String>,
    /// `--effort`; None for the CLI default.
    pub effort: Option<String>,
}

/// What a source hands over.
pub struct Message {
    pub text: String,
    /// What the message covers, remembered with the standing thread so the
    /// source can tell next time whether anything is new.
    pub fingerprint: Option<String>,
}

impl Message {
    pub fn new(text: String) -> Message {
        Message { text, fingerprint: None }
    }
}

#[derive(Debug)]
pub enum Delivery {
    /// A new thread was created with the message as its first prompt.
    Started(Thread),
    /// Added to the thread's run that is still waiting in the queue.
    Appended(Thread),
    /// Delivered to the live agent or queued as a new run.
    Sent(Thread),
    /// Not deliverable now; the source offers it again later.
    Deferred(String),
}

impl Delivery {
    pub fn thread(&self) -> Option<&Thread> {
        match self {
            Delivery::Started(t) | Delivery::Appended(t) | Delivery::Sent(t) => Some(t),
            Delivery::Deferred(_) => None,
        }
    }
}

fn supervisor(app: &AppHandle) -> AppResult<Supervisor> {
    app.try_state::<AgentsState>()
        .map(|s| s.supervisor.clone())
        .ok_or_else(|| AppError::Internal("agents are not running yet".into()))
}

/// Deliver to the source's standing thread, starting one when there is none
/// it can use, and remember it (with the message's fingerprint).
pub async fn deliver(app: &AppHandle, db: &Db, to: &Standing<'_>, msg: Message) -> AppResult<Delivery> {
    deliver_with(app, db, to, msg, &NewThreadOpts::default()).await
}

/// [`deliver`] with the permission mode and effort a new thread gets.
pub async fn deliver_with(app: &AppHandle, db: &Db, to: &Standing<'_>, msg: Message, opts: &NewThreadOpts) -> AppResult<Delivery> {
    let sup = supervisor(app)?;
    let (kind, owner, repo) = (to.kind, to.owner_id, to.repo_id);
    let existing = db.call(move |c| standing(c, kind, owner, repo)).await?;
    let delivery = match existing {
        None => start(app, db, &sup, to, msg.text, opts).await?,
        Some(row) => to_thread(app, db, &sup, row.thread_id, msg.text).await?,
    };
    if let Some(t) = delivery.thread() {
        let (tid, fp) = (t.id.clone(), msg.fingerprint);
        db.call(move |c| standing::record(c, kind, owner, repo, &tid, fp.as_deref())).await?;
    }
    Ok(delivery)
}

/// Start a new, ordinary thread with the message (not a standing one, so
/// settle and cleanup treat it like any other thread).
pub async fn start_fresh(app: &AppHandle, db: &Db, to: &Standing<'_>, text: String, opts: &NewThreadOpts) -> AppResult<Delivery> {
    let sup = supervisor(app)?;
    start(app, db, &sup, to, text, opts).await
}

/// Deliver to one existing thread (a help request's outcome goes back to the
/// thread that asked). Archived or removed threads are an error.
pub async fn deliver_to(app: &AppHandle, db: &Db, thread_id: String, msg: Message) -> AppResult<Delivery> {
    let sup = supervisor(app)?;
    to_thread(app, db, &sup, thread_id, msg.text).await
}

async fn start(app: &AppHandle, db: &Db, sup: &Supervisor, to: &Standing<'_>, text: String, opts: &NewThreadOpts) -> AppResult<Delivery> {
    let input = StartInput {
        repo_id: to.repo_id,
        prompt: text,
        model: to.model,
        permission_mode: opts.permission_mode.clone().unwrap_or_else(|| PERMISSION_MODE.into()),
        worktree_path: None,
        title: Some(to.title.to_string()),
        effort: opts.effort.clone(),
        attachments: Vec::new(),
        base_ref: None,
    };
    threads::start_thread(app, db, sup, input).await.map(Delivery::Started)
}

async fn to_thread(app: &AppHandle, db: &Db, sup: &Supervisor, thread_id: String, text: String) -> AppResult<Delivery> {
    let tid = thread_id.clone();
    match db.call(move |c| queries::pending_run(c, &tid)).await? {
        Some(p) if p.state == RunState::PausedLimit => return Ok(Delivery::Deferred("the thread is paused by a usage limit".into())),
        Some(p) if p.prompt_len + text.len() as i64 > MAX_QUEUED_PROMPT => {
            return Ok(Delivery::Deferred("the queued message is already long".into()))
        }
        Some(p) => {
            if let Some(thread) = lifecycle::append(app, db, p.id, text.clone()).await? {
                return Ok(Delivery::Appended(thread));
            }
        }
        None => {}
    }
    match threads::send_follow_up(app, db, sup, thread_id, text).await {
        Ok(thread) => Ok(Delivery::Sent(thread)),
        Err(AppError::Conflict(why)) => Ok(Delivery::Deferred(why)),
        Err(e) => Err(e),
    }
}
