//! Permission prompts a run is waiting on: pending → allowed | denied |
//! expired. A prompt moves its run to `needs_you`; the run is working again
//! once none is left pending, and a run that stops expires its prompts.

use rusqlite::{params, Connection, OptionalExtension};

use super::{transition_sync, ThreadUpdated};
use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;
use crate::modules::agents::model::{perm_from_row, PermissionRequest, PERM_COLS};
use crate::modules::agents::state::RunState;

/// `agents_permission_requests.state`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermState {
    Pending,
    Allowed,
    Denied,
    Expired,
}

impl PermState {
    pub fn as_str(self) -> &'static str {
        match self {
            PermState::Pending => "pending",
            PermState::Allowed => "allowed",
            PermState::Denied => "denied",
            PermState::Expired => "expired",
        }
    }
}

/// Record a prompt that needs the owner and move its run to `needs_you`.
/// `suggestions_json` is the output of `policy::session_updates`, if any;
/// `tool_use_id` is the call the CLI asks about.
pub fn ask_sync(
    c: &Connection,
    run_id: i64,
    request_id: &str,
    tool_name: &str,
    input_json: &str,
    suggestions_json: Option<&str>,
    tool_use_id: Option<&str>,
) -> AppResult<Option<ThreadUpdated>> {
    let tx = c.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO agents_permission_requests(run_id, request_id, tool_name, input_json, state, suggestions_json, tool_use_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![run_id, request_id, tool_name, input_json, PermState::Pending.as_str(), suggestions_json, tool_use_id],
    )?;
    let out = transition_sync(&tx, run_id, RunState::NeedsYou, None)?;
    tx.commit()?;
    Ok(out)
}

/// Claim a pending prompt with the owner's answer, so a second answer finds
/// nothing pending. Returns `(run_id, thread_id)`.
pub fn claim_sync(c: &Connection, request_id: &str, allow: bool, message: Option<&str>) -> AppResult<(i64, String)> {
    let row: Option<(i64, String)> = c
        .query_row(
            "SELECT p.run_id, r.thread_id FROM agents_permission_requests p JOIN agents_runs r ON r.id = p.run_id
             WHERE p.request_id = ?1 AND p.state = ?2",
            params![request_id, PermState::Pending.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let row = row.ok_or_else(|| AppError::not_found("pending permission request"))?;
    let to = if allow { PermState::Allowed } else { PermState::Denied };
    let n = c.execute(
        "UPDATE agents_permission_requests SET state = ?2, decided_at = ?3, message = ?4 WHERE request_id = ?1 AND state = ?5",
        params![request_id, to.as_str(), now_rfc3339(), message, PermState::Pending.as_str()],
    )?;
    if n == 0 {
        return Err(AppError::not_found("pending permission request"));
    }
    Ok(row)
}

/// A pending prompt's tool input and stored session rules, for "Allow for
/// this session". Not found once it has been answered.
pub fn session_rules_sync(c: &Connection, request_id: &str) -> AppResult<(String, Option<String>)> {
    c.query_row(
        "SELECT input_json, suggestions_json FROM agents_permission_requests WHERE request_id = ?1 AND state = ?2",
        params![request_id, PermState::Pending.as_str()],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()?
    .ok_or_else(|| AppError::not_found("pending permission request"))
}

/// An answer that could not reach the agent.
pub fn expire_sync(c: &Connection, request_id: &str, message: &str) -> AppResult<()> {
    c.execute(
        "UPDATE agents_permission_requests SET state = ?2, message = ?3 WHERE request_id = ?1",
        params![request_id, PermState::Expired.as_str(), message],
    )?;
    Ok(())
}

/// Back to `working` once the run has no prompt left pending.
pub fn settle_sync(c: &Connection, run_id: i64) -> AppResult<Option<ThreadUpdated>> {
    let pending: i64 = c.query_row(
        "SELECT COUNT(*) FROM agents_permission_requests WHERE run_id = ?1 AND state = ?2",
        params![run_id, PermState::Pending.as_str()],
        |r| r.get(0),
    )?;
    if pending > 0 {
        return Ok(None);
    }
    transition_sync(c, run_id, RunState::Working, None)
}

/// Nobody can answer a prompt from a run that is no longer running.
pub(super) fn expire_for_run(c: &Connection, run_id: i64, now: &str) -> AppResult<()> {
    c.execute(
        "UPDATE agents_permission_requests SET state = ?3, decided_at = ?2, message = 'the run ended before an answer'
         WHERE run_id = ?1 AND state = ?4",
        params![run_id, now, PermState::Expired.as_str(), PermState::Pending.as_str()],
    )?;
    Ok(())
}

/// Every prompt still pending, refused with `message` (the app restarted).
pub(super) fn deny_all_pending(c: &Connection, message: &str) -> AppResult<()> {
    c.execute(
        "UPDATE agents_permission_requests SET state = ?3, decided_at = ?1, message = ?2 WHERE state = ?4",
        params![now_rfc3339(), message, PermState::Denied.as_str(), PermState::Pending.as_str()],
    )?;
    Ok(())
}

/// A thread's prompts waiting for the owner. A prompt about a subagent's
/// tool call is labelled with the subagent's description, found through the
/// call's transcript item and its parent Task item (when both are stored).
pub fn pending(c: &Connection, thread_id: &str) -> AppResult<Vec<PermissionRequest>> {
    let sql = format!(
        "SELECT {}, (SELECT parent.input_json FROM agents_items i
                      JOIN agents_items parent ON parent.run_id = i.run_id AND parent.item_id = i.parent_tool_use_id
                      WHERE i.run_id = p.run_id AND i.item_id = p.tool_use_id)
         FROM agents_permission_requests p JOIN agents_runs r ON r.id = p.run_id
         WHERE p.state = ?2 AND r.thread_id = ?1 ORDER BY p.id",
        PERM_COLS.split(", ").map(|c| format!("p.{c}")).collect::<Vec<_>>().join(", ")
    );
    let mut st = c.prepare(&sql)?;
    let v = st
        .query_map(params![thread_id, PermState::Pending.as_str()], |r| {
            let parent_input: Option<String> = r.get(11)?;
            Ok(PermissionRequest { subagent: parent_input.as_deref().and_then(subagent_label), ..perm_from_row(r)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

/// A Task/Agent call's `description` ("Find the flaky test"), or its subagent type.
fn subagent_label(input_json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(input_json).ok()?;
    ["description", "subagent_type"]
        .iter()
        .find_map(|k| v.get(*k).and_then(serde_json::Value::as_str).map(str::trim).filter(|s| !s.is_empty()))
        .map(str::to_string)
}
