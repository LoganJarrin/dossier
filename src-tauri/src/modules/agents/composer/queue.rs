//! Follow-ups waiting for the thread's next run. Two kinds:
//!
//! - held: the owner chose Queue while a run was live, or sent while a run
//!   was already waiting or paused. Kept in `agents_queued_messages` and
//!   delivered together as one new run once the current run ends well
//!   (`flush`); a failed or stopped run leaves them for "Send now".
//! - run: a queued run that never started (waiting on the concurrency cap,
//!   memory or usage). Its prompt can be edited or the run removed.
//!
//! A message steered into a live run went straight to the CLI's stdin, so
//! it can't be listed or edited any more.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tauri_specta::Event as _;

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;

use super::super::driver::UserInput;
use super::super::lifecycle;
use super::super::state::RunState;
use super::super::threads::check_prompt;

/// Held messages per thread.
pub const MAX_HELD: i64 = 20;
/// Text held per thread in all; the run they become stays under the 60k prompt cap.
pub const MAX_HELD_BYTES: i64 = 50_000;

/// Payload of `agents://queue-changed`: the thread's held messages changed.
#[derive(Serialize, Clone, Debug, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "agents://queue-changed")]
#[serde(rename_all = "camelCase")]
pub struct QueueChanged {
    pub thread_id: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum QueuedKind {
    /// Held by the composer for after the current run.
    Held,
    /// A queued run that hasn't started.
    Run,
}

/// One follow-up waiting for the next run.
#[derive(Serialize, Clone, Debug, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct QueuedMessage {
    /// The held row's id, or the run's id.
    pub id: i64,
    pub kind: QueuedKind,
    pub text: String,
    /// Worktree-relative image attachments.
    pub images: Vec<String>,
    pub created_at: String,
}

pub fn emit_changed(app: &AppHandle, thread_id: &str) {
    if let Err(e) = (QueueChanged { thread_id: thread_id.to_string() }).emit(app) {
        log::warn!("agents: could not announce a queue change on {thread_id}: {e}");
    }
}

fn images_json(images: &[String]) -> AppResult<String> {
    Ok(serde_json::to_string(images)?)
}

fn parse_images(s: String) -> Vec<String> {
    serde_json::from_str(&s).unwrap_or_default()
}

/// Hold a follow-up for the thread's next run.
pub fn hold_sync(c: &Connection, thread_id: &str, input: &UserInput) -> AppResult<QueuedMessage> {
    check_prompt(&input.text)?;
    let (count, bytes): (i64, i64) = c.query_row(
        "SELECT COUNT(*), COALESCE(SUM(LENGTH(text)), 0) FROM agents_queued_messages WHERE thread_id = ?1",
        [thread_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if count >= MAX_HELD {
        return Err(AppError::invalid(format!("{MAX_HELD} messages are already queued; send or remove some first")));
    }
    if bytes + input.text.len() as i64 > MAX_HELD_BYTES {
        return Err(AppError::invalid("the queue is full; send or remove a queued message first"));
    }
    let now = now_rfc3339();
    c.execute(
        "INSERT INTO agents_queued_messages(thread_id, text, images_json, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
        params![thread_id, input.text, images_json(&input.images)?, now],
    )?;
    Ok(QueuedMessage { id: c.last_insert_rowid(), kind: QueuedKind::Held, text: input.text.clone(), images: input.images.clone(), created_at: now })
}

/// Queued runs that never started first (they go first), then held messages, oldest first.
pub fn list_sync(c: &Connection, thread_id: &str) -> AppResult<Vec<QueuedMessage>> {
    let mut out = {
        let mut st = c.prepare(
            "SELECT id, prompt, images_json, created_at FROM agents_runs
             WHERE thread_id = ?1 AND state = ?2 AND started_at IS NULL ORDER BY id",
        )?;
        let rows = st
            .query_map(params![thread_id, RunState::Queued.as_str()], |r| {
                Ok(QueuedMessage { id: r.get(0)?, kind: QueuedKind::Run, text: r.get(1)?, images: parse_images(r.get(2)?), created_at: r.get(3)? })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    let mut st = c.prepare("SELECT id, text, images_json, created_at FROM agents_queued_messages WHERE thread_id = ?1 ORDER BY id")?;
    let held = st
        .query_map([thread_id], |r| {
            Ok(QueuedMessage { id: r.get(0)?, kind: QueuedKind::Held, text: r.get(1)?, images: parse_images(r.get(2)?), created_at: r.get(3)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    out.extend(held);
    Ok(out)
}

/// Replace a held message's text (its images stay).
pub fn edit_held_sync(c: &Connection, thread_id: &str, id: i64, text: &str) -> AppResult<()> {
    check_prompt(text)?;
    let others: i64 = c.query_row(
        "SELECT COALESCE(SUM(LENGTH(text)), 0) FROM agents_queued_messages WHERE thread_id = ?1 AND id <> ?2",
        params![thread_id, id],
        |r| r.get(0),
    )?;
    if others + text.len() as i64 > MAX_HELD_BYTES {
        return Err(AppError::invalid("the queue is full; shorten this or send a queued message first"));
    }
    let n = c.execute(
        "UPDATE agents_queued_messages SET text = ?3, updated_at = ?4 WHERE id = ?1 AND thread_id = ?2",
        params![id, thread_id, text, now_rfc3339()],
    )?;
    if n == 0 { Err(AppError::not_found("queued message")) } else { Ok(()) }
}

/// Take one held message out of the queue (to remove it or send it now).
pub fn take_held_sync(c: &Connection, thread_id: &str, id: i64) -> AppResult<QueuedMessage> {
    let row = c
        .query_row(
            "SELECT id, text, images_json, created_at FROM agents_queued_messages WHERE id = ?1 AND thread_id = ?2",
            params![id, thread_id],
            |r| Ok(QueuedMessage { id: r.get(0)?, kind: QueuedKind::Held, text: r.get(1)?, images: parse_images(r.get(2)?), created_at: r.get(3)? }),
        )
        .optional()?
        .ok_or_else(|| AppError::not_found("queued message"))?;
    c.execute("DELETE FROM agents_queued_messages WHERE id = ?1", [id])?;
    Ok(row)
}

/// Put back a message `take_held_sync` took when sending it failed, in its old place.
pub fn restore_sync(c: &Connection, thread_id: &str, m: &QueuedMessage) -> AppResult<()> {
    c.execute(
        "INSERT OR IGNORE INTO agents_queued_messages(id, thread_id, text, images_json, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![m.id, thread_id, m.text, images_json(&m.images)?, m.created_at, now_rfc3339()],
    )?;
    Ok(())
}

/// A message that is a Claude Code slash command (`/compact`, a repo command).
pub fn is_command(text: &str) -> bool {
    text.trim_start().strip_prefix('/').and_then(|r| r.chars().next()).is_some_and(|c| c.is_ascii_alphanumeric())
}

/// Take the held messages that go out together, oldest first: a slash
/// command alone (it must be the whole prompt), else everything up to the
/// next command. The rest stays for the run after.
pub fn take_batch_sync(c: &Connection, thread_id: &str) -> AppResult<Vec<UserInput>> {
    let mut st = c.prepare("SELECT id, text, images_json FROM agents_queued_messages WHERE thread_id = ?1 ORDER BY id")?;
    let all = st
        .query_map([thread_id], |r| Ok((r.get::<_, i64>(0)?, UserInput { text: r.get(1)?, images: parse_images(r.get(2)?) })))?
        .collect::<Result<Vec<_>, _>>()?;
    let take = match all.first() {
        None => 0,
        Some((_, first)) if is_command(&first.text) => 1,
        Some(_) => all.iter().position(|(_, m)| is_command(&m.text)).unwrap_or(all.len()),
    };
    let batch: Vec<(i64, UserInput)> = all.into_iter().take(take).collect();
    for (id, _) in &batch {
        c.execute("DELETE FROM agents_queued_messages WHERE id = ?1", [id])?;
    }
    Ok(batch.into_iter().map(|(_, m)| m).collect())
}

/// Several follow-ups as one prompt (blank line between) with every image; None when empty.
pub fn join(parts: Vec<UserInput>) -> Option<(String, Vec<String>)> {
    if parts.is_empty() {
        return None;
    }
    let text = parts.iter().map(|p| p.text.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
    let mut images: Vec<String> = Vec::new();
    for img in parts.into_iter().flat_map(|p| p.images) {
        if !images.contains(&img) {
            images.push(img);
        }
    }
    Some((text, images))
}

/// After a run ends: queue what its process never read (`late`) and, when
/// it finished well, the next batch of held messages, as one new run. A
/// held slash command goes alone, so the late ones join the queue behind
/// it. If a run is already waiting or the thread is paused, the late ones
/// are held instead of lost.
pub async fn flush(app: &AppHandle, db: &Db, thread_id: &str, late: Vec<UserInput>, include_held: bool) -> AppResult<()> {
    let (tid, parts) = (thread_id.to_string(), late.clone());
    let queued = lifecycle::queue_built_follow_up(app, db, tid.clone(), move |c| Ok(join(next_batch(c, &tid, parts, include_held)?)))
    .await;
    match queued {
        Ok(Some(_)) if include_held => emit_changed(app, thread_id),
        Ok(_) => {}
        Err(AppError::Conflict(_)) if !late.is_empty() => {
            let tid = thread_id.to_string();
            db.call(move |c| {
                let tx = c.unchecked_transaction()?;
                for input in &late {
                    hold_sync(&tx, &tid, input)?;
                }
                tx.commit()?;
                Ok(())
            })
            .await?;
            emit_changed(app, thread_id);
        }
        Err(AppError::Conflict(_)) => {}
        Err(e) => return Err(e),
    }
    Ok(())
}

/// What the next run is made of; `late` messages that can't join a held
/// slash command are held behind it (in the caller's transaction).
fn next_batch(c: &Connection, thread_id: &str, late: Vec<UserInput>, include_held: bool) -> AppResult<Vec<UserInput>> {
    let mut batch = if include_held { take_batch_sync(c, thread_id)? } else { Vec::new() };
    if batch.first().is_some_and(|m| is_command(&m.text)) {
        for input in &late {
            hold_sync(c, thread_id, input)?;
        }
        return Ok(batch);
    }
    batch.extend(late);
    Ok(batch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::agents::testkit;

    fn input(text: &str, images: &[&str]) -> UserInput {
        UserInput { text: text.into(), images: images.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn held_messages_are_listed_after_unstarted_runs() {
        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo_and_thread(c)?;
            testkit::Thread { id: "t2", worktree: "/tmp/wt2", ..Default::default() }.insert(c)?;
            assert!(list_sync(c, "t1")?.is_empty());
            let a = hold_sync(c, "t1", &input("first", &[".dossier/attachments/x-a.png"]))?;
            hold_sync(c, "t1", &input("second", &[]))?;
            hold_sync(c, "t2", &input("elsewhere", &[]))?;
            let run = lifecycle::queue_run(c, "t1", "queued run")?.run_id;

            let l = list_sync(c, "t1")?;
            assert_eq!(l.iter().map(|m| (m.kind, m.text.as_str())).collect::<Vec<_>>(), vec![(QueuedKind::Run, "queued run"), (QueuedKind::Held, "first"), (QueuedKind::Held, "second")]);
            assert_eq!(l[0].id, run);
            assert_eq!(l[1].images, vec![".dossier/attachments/x-a.png".to_string()]);
            assert_eq!(l[1].id, a.id);

            lifecycle::transition_sync(c, run, RunState::Starting, None)?;
            assert_eq!(list_sync(c, "t1")?.len(), 2, "a run that started is no longer queued");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn holding_is_validated_and_capped() {
        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo_and_thread(c)?;
            assert!(matches!(hold_sync(c, "t1", &input("  ", &[])), Err(AppError::Invalid(_))));
            assert!(matches!(hold_sync(c, "t1", &input(&"x".repeat(60_001), &[])), Err(AppError::Invalid(_))));
            hold_sync(c, "t1", &input(&"x".repeat(40_000), &[]))?;
            assert!(matches!(hold_sync(c, "t1", &input(&"y".repeat(10_001), &[])), Err(AppError::Invalid(_))), "over the per-thread total");
            c.execute("DELETE FROM agents_queued_messages", [])?;
            for i in 0..MAX_HELD {
                hold_sync(c, "t1", &input(&format!("m{i}"), &[]))?;
            }
            assert!(matches!(hold_sync(c, "t1", &input("one more", &[])), Err(AppError::Invalid(_))));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn edits_and_takes_stay_on_their_thread() {
        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo_and_thread(c)?;
            testkit::Thread { id: "t2", worktree: "/tmp/wt2", ..Default::default() }.insert(c)?;
            let m = hold_sync(c, "t1", &input("draft", &[".dossier/attachments/x-a.png"]))?;
            edit_held_sync(c, "t1", m.id, "final")?;
            assert!(matches!(edit_held_sync(c, "t2", m.id, "hijack"), Err(AppError::NotFound(_))));
            assert!(matches!(edit_held_sync(c, "t1", m.id, ""), Err(AppError::Invalid(_))));
            assert!(matches!(edit_held_sync(c, "t1", m.id, &"x".repeat(MAX_HELD_BYTES as usize + 1)), Err(AppError::Invalid(_))));
            assert!(matches!(take_held_sync(c, "t2", m.id), Err(AppError::NotFound(_))));

            let taken = take_held_sync(c, "t1", m.id)?;
            assert_eq!((taken.text.as_str(), taken.images.len()), ("final", 1));
            assert!(list_sync(c, "t1")?.is_empty());
            assert!(matches!(take_held_sync(c, "t1", m.id), Err(AppError::NotFound(_))));
            restore_sync(c, "t1", &taken)?;
            let back = list_sync(c, "t1")?;
            assert_eq!((back[0].id, back[0].text.as_str(), back[0].created_at.as_str()), (m.id, "final", m.created_at.as_str()));

            hold_sync(c, "t1", &input("second", &[]))?;
            let all = take_batch_sync(c, "t1")?;
            assert_eq!(all.iter().map(|u| u.text.as_str()).collect::<Vec<_>>(), vec!["final", "second"]);
            assert!(list_sync(c, "t1")?.is_empty());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn queued_runs_edit_and_cancel_only_before_they_start() {
        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo_and_thread(c)?;
            testkit::Thread { id: "t2", worktree: "/tmp/wt2", ..Default::default() }.insert(c)?;
            let run = lifecycle::queue_run(c, "t1", "old")?.run_id;
            lifecycle::edit_queued_sync(c, "t1", run, "new")?;
            assert_eq!(crate::modules::agents::store::get_run(c, run)?.prompt, "new");
            assert!(matches!(lifecycle::edit_queued_sync(c, "t2", run, "x"), Err(AppError::NotFound(_))));
            assert!(matches!(lifecycle::cancel_queued_sync(c, "t2", run), Err(AppError::NotFound(_))));
            lifecycle::transition_sync(c, run, RunState::Starting, None)?;
            assert!(matches!(lifecycle::edit_queued_sync(c, "t1", run, "late"), Err(AppError::Conflict(_))));
            assert!(matches!(lifecycle::cancel_queued_sync(c, "t1", run), Err(AppError::Conflict(_))));

            let other = lifecycle::queue_run(c, "t2", "drop me")?.run_id;
            lifecycle::cancel_queued_sync(c, "t2", other)?;
            assert_eq!(crate::modules::agents::store::get_run(c, other)?.state, RunState::Cancelled);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn a_held_slash_command_goes_out_alone() {
        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo_and_thread(c)?;
            assert!(is_command("/compact") && is_command("  /review the diff") && !is_command("use /tmp") && !is_command("/ x") && !is_command(""));
            for t in ["fix the test", "and the lint", "/compact", "then deploy", "/review", "/clear-cache"] {
                hold_sync(c, "t1", &input(t, &[]))?;
            }
            let texts = |v: Vec<UserInput>| v.into_iter().map(|u| u.text).collect::<Vec<_>>();
            assert_eq!(texts(take_batch_sync(c, "t1")?), vec!["fix the test", "and the lint"]);
            assert_eq!(texts(next_batch(c, "t1", vec![input("late one", &[])], true)?), vec!["/compact"]);
            let left: Vec<String> = list_sync(c, "t1")?.into_iter().map(|m| m.text).collect();
            assert_eq!(left, vec!["then deploy", "/review", "/clear-cache", "late one"], "late messages wait behind the command");
            assert_eq!(texts(next_batch(c, "t1", vec![input("steered", &[])], true)?), vec!["then deploy", "steered"]);
            assert_eq!(texts(take_batch_sync(c, "t1")?), vec!["/review"]);
            assert_eq!(texts(take_batch_sync(c, "t1")?), vec!["/clear-cache"]);
            assert_eq!(texts(take_batch_sync(c, "t1")?), vec!["late one"]);
            assert!(take_batch_sync(c, "t1")?.is_empty());
            assert_eq!(texts(next_batch(c, "t1", vec![input("only late", &[])], false)?), vec!["only late"]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn follow_ups_join_into_one_turn() {
        assert_eq!(join(vec![]), None);
        assert_eq!(join(vec![input("a", &[])]), Some(("a".into(), vec![])));
        let j = join(vec![input("a\n", &["i1"]), input(" ", &["i1", "i2"]), input("b", &[])]).unwrap();
        assert_eq!(j, ("a\n\nb".to_string(), vec!["i1".to_string(), "i2".to_string()]));
    }
}
