//! PR watch: after the CI poller (`ci::poll_once`) refreshes a finished
//! thread with an open PR, one GraphQL read of that PR (`parse::QUERY`)
//! serves two things. New review feedback (a review requesting changes or
//! with a written body, inline and conversation comments, bots and resolved
//! threads left out) and a new merge conflict go to the thread as a
//! follow-up through the inbox; a per-thread, per-PR cursor in
//! `agents_pr_watch` makes each item go once, and only moves once the
//! inbox took the message. The first read of a PR only sets the cursor.
//! The per-repo switch (Settings, on by default) turns this off. The same
//! read feeds "Merge when checks pass" (`auto_merge`).

pub mod parse;
#[cfg(test)]
mod tests;

use std::path::Path;

use rusqlite::Connection;
use tauri::AppHandle;

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};

use super::ci::Target;
use super::gh::{self, argv, GH_TIMEOUT};
use super::github_store;
use super::inbox::{self, Delivery, Message};
use super::merge_store;
use super::store;

pub use parse::{baseline, parse_snapshot, since, wake_prompt, Cursor, PrSnapshot};

/// `gh api graphql` for one PR of `owner/name` (already a checked slug).
pub async fn fetch(slug: &str, number: i64) -> AppResult<PrSnapshot> {
    let (owner, name) = slug.split_once('/').ok_or_else(|| AppError::invalid("not an owner/name repository"))?;
    let args = argv(&[
        "api",
        "graphql",
        "-f",
        &format!("query={}", parse::QUERY),
        "-f",
        &format!("owner={owner}"),
        "-f",
        &format!("name={name}"),
        "-F",
        &format!("number={number}"),
    ]);
    parse_snapshot(&gh::gh(Path::new("/"), &args, GH_TIMEOUT).await?)
}

/// What one pass needs to know about a thread from the database.
#[derive(Debug, Clone)]
pub struct Inputs {
    pub watch: bool,
    pub auto_merge: bool,
    pub cursor: Option<Cursor>,
    pub default_branch: String,
}

/// None unless the thread's PR is open.
pub fn inputs(c: &Connection, thread_id: &str, pr_number: i64) -> AppResult<Option<Inputs>> {
    let open = merge_store::get_merge(c, thread_id)?.is_some_and(|m| m.pr_state == "open" && m.pr_number == Some(pr_number));
    if !open {
        return Ok(None);
    }
    let thread = store::get_thread(c, thread_id)?;
    let repo = store::get_repo(c, thread.repo_id)?;
    Ok(Some(Inputs {
        watch: github_store::pr_watch_enabled(c, repo.id)?,
        auto_merge: github_store::get(c, thread_id)?.auto_merge,
        cursor: github_store::cursor(c, thread_id, pr_number)?,
        default_branch: repo.default_branch,
    }))
}

/// What to do with one read.
#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    /// First read of this PR: store the cursor, deliver nothing.
    Baseline(Cursor),
    /// Nothing worth a message; store the cursor when it moved.
    Quiet(Option<Cursor>),
    /// Deliver `text`; store `next` only once the inbox took it.
    Deliver { text: String, next: Cursor },
}

pub fn plan(cursor: Option<&Cursor>, pr_number: i64, base: &str, snap: &PrSnapshot) -> Plan {
    let Some(cur) = cursor else { return Plan::Baseline(baseline(snap)) };
    let (wake, next) = since(cur, snap);
    if wake.is_empty() {
        return Plan::Quiet(Some(next).filter(|n| n != cur));
    }
    Plan::Deliver { text: wake_prompt(pr_number, base, &wake), next }
}

/// The cursor to store after offering a message: the new one when the inbox
/// took it, none (offer it again next pass) when it was deferred.
pub fn cursor_after(delivery: &Delivery, next: Cursor) -> Option<Cursor> {
    match delivery {
        Delivery::Deferred(_) => None,
        _ => Some(next),
    }
}

async fn store_cursor(db: &Db, thread_id: &str, pr_number: i64, cur: Cursor) -> AppResult<()> {
    let id = thread_id.to_string();
    db.call(move |c| github_store::put_cursor(c, &id, pr_number, &cur)).await
}

async fn watch(app: &AppHandle, db: &Db, t: &Target, pr_number: i64, inputs: &Inputs, snap: &PrSnapshot) -> AppResult<()> {
    let base = if snap.base_ref.is_empty() { inputs.default_branch.as_str() } else { snap.base_ref.as_str() };
    match plan(inputs.cursor.as_ref(), pr_number, base, snap) {
        Plan::Baseline(cur) => store_cursor(db, &t.thread_id, pr_number, cur).await,
        Plan::Quiet(None) => Ok(()),
        Plan::Quiet(Some(cur)) => store_cursor(db, &t.thread_id, pr_number, cur).await,
        Plan::Deliver { text, next } => {
            let delivery = inbox::deliver_to(app, db, t.thread_id.clone(), Message::new(text)).await?;
            match cursor_after(&delivery, next) {
                Some(cur) => {
                    log::info!("agents: PR #{pr_number} feedback sent to thread {}", t.thread_id);
                    store_cursor(db, &t.thread_id, pr_number, cur).await
                }
                None => {
                    if let Delivery::Deferred(why) = &delivery {
                        log::info!("agents: PR #{pr_number} feedback for {} waits: {why}", t.thread_id);
                    }
                    Ok(())
                }
            }
        }
    }
}

/// After `ci::refresh` stored a target's CI: watch its PR and consider
/// auto-merging it. Calls gh only when one of the two is on.
pub async fn after_refresh(app: &AppHandle, db: &Db, t: &Target) -> AppResult<()> {
    let Some(number) = t.pr_number else { return Ok(()) };
    let id = t.thread_id.clone();
    let Some(inputs) = db.call(move |c| inputs(c, &id, number)).await? else { return Ok(()) };
    if !inputs.watch && !inputs.auto_merge {
        return Ok(());
    }
    let snap = fetch(&t.slug, number).await?;
    if snap.state != "OPEN" {
        return Ok(());
    }
    if inputs.watch {
        watch(app, db, t, number, &inputs, &snap).await?;
    }
    if inputs.auto_merge {
        super::auto_merge::consider(app, db, t, &snap).await;
    }
    Ok(())
}
