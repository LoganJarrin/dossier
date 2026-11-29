//! Settle and snooze writes (`agents_030_settle_snooze`). Settling marks a
//! thread done for now; the next run queued on it reopens it
//! (`runs::queue_run_with`). Snoozing hides it until a time; the wake job
//! clears an expired snooze and leaves `woke_at` as the marker. The two are
//! exclusive: each clears the other.

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{params, Connection, OptionalExtension};

use super::{snapshot, ThreadUpdated};
use crate::core::error::{AppError, AppResult};
use crate::modules::agents::queries::{ensure_inactive, Scope};

/// Why a thread settled (`agents_threads.settle_reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettleReason {
    Owner,
    /// No activity for `settle::IDLE_DAYS` days.
    Idle,
    /// Its pull request merged.
    Merged,
}

impl SettleReason {
    pub fn as_str(self) -> &'static str {
        match self {
            SettleReason::Owner => "owner",
            SettleReason::Idle => "idle",
            SettleReason::Merged => "merged",
        }
    }
}

/// The longest snooze accepted.
pub const MAX_SNOOZE_DAYS: i64 = 366;

/// An instant in the `now_rfc3339` shape (UTC, milliseconds, `Z`), so stored
/// times compare as strings.
pub fn instant(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Parse an RFC 3339 time from the webview into the stored shape.
pub fn parse_instant(s: &str) -> AppResult<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s.trim()).map(|t| t.with_timezone(&Utc)).map_err(|_| AppError::invalid("that is not a valid time"))
}

struct Row {
    archived: bool,
    side: bool,
}

fn thread_row(c: &Connection, thread_id: &str) -> AppResult<Row> {
    c.query_row(
        "SELECT archived, side_of_thread_id IS NOT NULL FROM agents_threads WHERE id = ?1",
        [thread_id],
        |r| Ok(Row { archived: r.get::<_, i64>(0)? != 0, side: r.get(1)? }),
    )
    .optional()?
    .ok_or_else(|| AppError::not_found("thread"))
}

fn check_listed(row: &Row, what: &str) -> AppResult<()> {
    if row.side {
        return Err(AppError::invalid(format!("a side chat can't be {what}")));
    }
    if row.archived {
        return Err(AppError::invalid("unarchive the thread first"));
    }
    Ok(())
}

/// Settle a thread (refused while a run is queued, live or paused). Its
/// activity time stays, so settling doesn't reorder the lists.
pub fn settle_thread_sync(c: &Connection, thread_id: &str, reason: SettleReason, now: DateTime<Utc>) -> AppResult<ThreadUpdated> {
    check_listed(&thread_row(c, thread_id)?, "settled")?;
    ensure_inactive(c, Scope::Thread(thread_id), "stop or cancel the thread's run before settling it")?;
    c.execute(
        "UPDATE agents_threads SET settled_at = ?2, settle_reason = ?3, snoozed_until = NULL, woke_at = NULL WHERE id = ?1",
        params![thread_id, instant(now), reason.as_str()],
    )?;
    snapshot(c, thread_id)
}

/// Take a thread out of Settled. Counts as activity, so the idle rule
/// doesn't settle it again on its next pass.
pub fn unsettle_thread_sync(c: &Connection, thread_id: &str, now: DateTime<Utc>) -> AppResult<ThreadUpdated> {
    thread_row(c, thread_id)?;
    c.execute(
        "UPDATE agents_threads SET settled_at = NULL, settle_reason = NULL, updated_at = ?2 WHERE id = ?1 AND settled_at IS NOT NULL",
        params![thread_id, instant(now)],
    )?;
    snapshot(c, thread_id)
}

/// Snooze until `until` (in the future, at most a year away). A run may keep
/// working meanwhile; its notifications are muted.
pub fn snooze_sync(c: &Connection, thread_id: &str, until: DateTime<Utc>, now: DateTime<Utc>) -> AppResult<ThreadUpdated> {
    check_listed(&thread_row(c, thread_id)?, "snoozed")?;
    if until <= now {
        return Err(AppError::invalid("pick a time in the future"));
    }
    if until > now + chrono::Duration::days(MAX_SNOOZE_DAYS) {
        return Err(AppError::invalid("snooze for at most a year"));
    }
    c.execute(
        "UPDATE agents_threads SET snoozed_until = ?2, woke_at = NULL, settled_at = NULL, settle_reason = NULL WHERE id = ?1",
        params![thread_id, instant(until)],
    )?;
    snapshot(c, thread_id)
}

/// "Wake now" on a snoozed thread: back in the list as fresh activity. On a
/// thread that already woke, only the marker is cleared (the owner saw it).
pub fn wake_sync(c: &Connection, thread_id: &str, now: DateTime<Utc>) -> AppResult<ThreadUpdated> {
    thread_row(c, thread_id)?;
    let n = c.execute(
        "UPDATE agents_threads SET snoozed_until = NULL, woke_at = NULL, updated_at = ?2 WHERE id = ?1 AND snoozed_until IS NOT NULL",
        params![thread_id, instant(now)],
    )?;
    if n == 0 {
        c.execute("UPDATE agents_threads SET woke_at = NULL WHERE id = ?1", [thread_id])?;
    }
    snapshot(c, thread_id)
}

/// Snoozes that ran out by `now`: cleared, with `woke_at` set to when they
/// were due and the thread's activity time moved to now (so it comes back at
/// the top and the idle rule starts over).
pub fn wake_due_sync(c: &Connection, now: DateTime<Utc>) -> AppResult<Vec<ThreadUpdated>> {
    let now_s = instant(now);
    let tx = c.unchecked_transaction()?;
    let ids: Vec<String> = {
        let mut st = tx.prepare("SELECT id FROM agents_threads WHERE snoozed_until IS NOT NULL AND snoozed_until <= ?1 ORDER BY snoozed_until")?;
        let v = st.query_map([&now_s], |r| r.get(0))?.collect::<Result<Vec<_>, _>>()?;
        v
    };
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        tx.execute(
            "UPDATE agents_threads SET woke_at = snoozed_until, snoozed_until = NULL, updated_at = ?2 WHERE id = ?1",
            params![id, now_s],
        )?;
        out.push(snapshot(&tx, &id)?);
    }
    tx.commit()?;
    Ok(out)
}

/// Whether the thread is snoozed at `now` (its notifications are muted).
pub fn is_snoozed(c: &Connection, thread_id: &str, now: DateTime<Utc>) -> AppResult<bool> {
    Ok(c
        .query_row(
            "SELECT snoozed_until IS NOT NULL AND snoozed_until > ?2 FROM agents_threads WHERE id = ?1",
            params![thread_id, instant(now)],
            |r| r.get::<_, bool>(0),
        )
        .optional()?
        .unwrap_or(false))
}

/// A new run reopens a settled thread and clears a woke marker; a snooze
/// stays until it runs out (the run works in the background, muted).
pub(super) fn reopen_on_run(c: &Connection, thread_id: &str) -> AppResult<()> {
    c.execute(
        "UPDATE agents_threads SET settled_at = NULL, settle_reason = NULL, woke_at = NULL
         WHERE id = ?1 AND (settled_at IS NOT NULL OR woke_at IS NOT NULL)",
        [thread_id],
    )?;
    Ok(())
}
