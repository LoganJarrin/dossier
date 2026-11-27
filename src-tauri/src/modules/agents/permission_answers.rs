//! Answers to permission prompts beyond plain Allow / Deny (those stay in
//! `runs::agents_permission_answer`): "Allow for this session", and a reply
//! typed in the composer while a prompt waits, which answers a question or
//! declines any other prompt with the reply as the reason the agent reads.
//!
//! A session rule only stops the CLI from asking. The PreToolUse path guard
//! (`path_hook`, matcher `*`, fails closed) and the OS sandbox (`sandbox`)
//! do not read permission rules, so they still check every call.

use serde_json::{json, Map, Value};
use tauri::{AppHandle, State};

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

use super::driver::DriverMsg;
use super::lifecycle;
use super::model::{PermissionRequest, Thread};
use super::store;
use super::stream;
use super::supervisor::Supervisor;
use super::threads;
use super::AgentsState;

/// Claim the prompt and send `line` to the live agent; returns the run to
/// settle. A prompt whose agent has stopped is expired instead.
async fn send_answer(db: &Db, supervisor: &Supervisor, request_id: String, allow: bool, message: Option<String>, line: String) -> AppResult<i64> {
    let (run_id, thread_id) = lifecycle::claim_permission(db, request_id.clone(), allow, message).await?;
    if !supervisor.send(&thread_id, DriverMsg::Control(line)) {
        lifecycle::expire_permission(db, request_id, "the agent is no longer running").await?;
        return Err(AppError::Conflict("the agent is no longer running".into()));
    }
    Ok(run_id)
}

fn parse_stored(json: &str, what: &str) -> AppResult<Value> {
    serde_json::from_str(json).map_err(|e| AppError::Internal(format!("the stored {what} is not JSON: {e}")))
}

/// Allow this call and add the prompt's stored session rules, so the agent
/// is not asked again for matching calls until its process exits.
#[tauri::command]
#[specta::specta]
pub async fn agents_permission_allow_session(state: State<'_, AppState>, agents: State<'_, AgentsState>, request_id: String) -> AppResult<()> {
    let rid = request_id.clone();
    let (input_json, rules) = state.db.call(move |c| lifecycle::session_rules_sync(c, &rid)).await?;
    let rules = rules.ok_or_else(|| AppError::invalid("this request has nothing to allow for the session"))?;
    let line = stream::control_allow_session(&request_id, parse_stored(&input_json, "tool input")?, parse_stored(&rules, "session rules")?);
    let run_id = send_answer(&state.db, &agents.supervisor, request_id, true, Some("allowed for this session".into()), line).await?;
    lifecycle::settle_permissions(&agents.app, &state.db, run_id).await
}

/// What the agent reads when the owner answers a prompt by typing a reply.
pub fn reply_reason(reply: &str) -> String {
    format!("The owner declined this and said:\n{}", reply.trim())
}

/// How an AskUserQuestion prompt reads a composer reply.
pub fn answer_text(reply: &str) -> String {
    format!("The owner answered in their own words:\n{}", reply.trim())
}

/// The answer a composer reply gives one pending prompt: `(allow, note, line)`.
/// An AskUserQuestion is answered through the same path as `PermissionCard`'s
/// option cards (allow with `updatedInput: {questions, answers}`), with the
/// reply as every question's answer; one whose questions can't be read gets
/// the reply as a deny reason instead. Every other tool is declined.
fn reply_answer(p: &PermissionRequest, reply: &str) -> (bool, String, String) {
    if p.tool_name != "AskUserQuestion" {
        let reason = reply_reason(reply);
        let line = stream::control_deny(&p.request_id, &reason);
        return (false, reason, line);
    }
    let text = answer_text(reply);
    let input: Value = serde_json::from_str(&p.input_json).unwrap_or(Value::Null);
    let answers: Map<String, Value> = input["questions"]
        .as_array()
        .map(|qs| qs.iter().filter_map(|q| q["question"].as_str()).map(|q| (q.to_string(), Value::String(text.clone()))).collect())
        .unwrap_or_default();
    if answers.is_empty() {
        let line = stream::control_deny(&p.request_id, &text);
        return (false, text, line);
    }
    let updated = json!({ "questions": input["questions"].clone(), "answers": answers });
    (true, text, stream::control_allow(&p.request_id, Some(updated)))
}

/// Answer every prompt the thread waits on with `reply`: AskUserQuestion
/// takes it as the owner's answer, anything else is declined with it as the reason.
/// False when nothing was answered (none pending, or the agent stopped), so
/// the caller sends the reply as a normal follow-up and it is never lost.
pub(super) async fn answer_pending_with_reply(app: &AppHandle, db: &Db, supervisor: &Supervisor, thread_id: &str, reply: &str) -> AppResult<bool> {
    let tid = thread_id.to_string();
    let pending = db.call(move |c| lifecycle::pending_permissions(c, &tid)).await?;
    let mut settle = Vec::new();
    for p in pending {
        let (allow, note, line) = reply_answer(&p, reply);
        match send_answer(db, supervisor, p.request_id.clone(), allow, Some(note), line).await {
            Ok(run_id) => settle.push(run_id),
            Err(e) => log::info!("agents: a reply could not answer {}: {e}", p.request_id),
        }
    }
    // The agent already has the reply once a deny went out, so a failed
    // settle is logged rather than sending the reply again as a follow-up.
    settle.dedup();
    for run_id in &settle {
        if let Err(e) = lifecycle::settle_permissions(app, db, *run_id).await {
            log::warn!("agents: run {run_id} not settled after a reply: {e}");
        }
    }
    Ok(!settle.is_empty())
}

/// The thread composer's send: while a permission prompt waits, the text
/// answers it (`reply_answer`); otherwise it is a
/// normal follow-up. Other senders (review comments, CI fixes, automations)
/// use `agents_thread_send` and never answer the owner's prompts.
#[tauri::command]
#[specta::specta]
pub async fn agents_thread_reply(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String, prompt: String) -> AppResult<Thread> {
    threads::check_prompt(&prompt)?;
    if answer_pending_with_reply(&agents.app, &state.db, &agents.supervisor, &thread_id, &prompt).await? {
        return state.db.call(move |c| store::get_thread(c, &thread_id)).await;
    }
    threads::send_follow_up(&agents.app, &state.db, &agents.supervisor, thread_id, prompt).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_becomes_the_deny_reason() {
        assert_eq!(reply_reason("  use pnpm, not npm\n"), "The owner declined this and said:\nuse pnpm, not npm");
        let v: Value = serde_json::from_str(&stream::control_deny("r1", &reply_reason("stop"))).unwrap();
        assert_eq!(v["response"]["response"]["behavior"], "deny");
        assert_eq!(v["response"]["response"]["message"], "The owner declined this and said:\nstop");
    }

    fn pending(tool: &str, input_json: &str) -> PermissionRequest {
        PermissionRequest {
            id: 1,
            run_id: 1,
            request_id: "r1".into(),
            tool_name: tool.into(),
            input_json: input_json.into(),
            state: "pending".into(),
            decided_at: None,
            message: None,
            created_at: String::new(),
            suggestions_json: None,
            tool_use_id: None,
            subagent: None,
        }
    }

    #[test]
    fn a_reply_answers_a_question_and_declines_anything_else() {
        let q = r#"{"questions":[{"question":"Which package manager?","options":[{"label":"npm"},{"label":"pnpm"}]}]}"#;
        let (allow, note, line) = reply_answer(&pending("AskUserQuestion", q), " pnpm, pinned to 10 ");
        assert!(allow);
        assert_eq!(note, "The owner answered in their own words:\npnpm, pinned to 10");
        let v: Value = serde_json::from_str(&line).unwrap();
        let resp = &v["response"]["response"];
        assert_eq!(resp["behavior"], "allow");
        assert_eq!(resp["updatedInput"]["questions"][0]["question"], "Which package manager?");
        assert_eq!(resp["updatedInput"]["answers"]["Which package manager?"], "The owner answered in their own words:\npnpm, pinned to 10");

        let (allow, _, line) = reply_answer(&pending("AskUserQuestion", "{}"), "pnpm");
        let v: Value = serde_json::from_str(&line).unwrap();
        assert!(!allow, "a question it can't read still gets the reply");
        assert_eq!(v["response"]["response"]["message"], "The owner answered in their own words:\npnpm");

        let (allow, note, line) = reply_answer(&pending("Bash", r#"{"command":"npm i"}"#), "use pnpm");
        let v: Value = serde_json::from_str(&line).unwrap();
        assert!(!allow);
        assert_eq!(note, "The owner declined this and said:\nuse pnpm");
        assert_eq!(v["response"]["response"]["behavior"], "deny");
    }
}
