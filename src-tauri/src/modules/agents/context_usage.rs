//! How full a thread's context window is: the token usage on the newest
//! main-agent `assistant` line it stored. A run's `result` totals are summed
//! over every turn, so they overstate the context; one message's usage is
//! what the model was last given. Subagent lines (with `parent_tool_use_id`)
//! have their own context and are skipped. Read-only, from stored events.

use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::Value;
use tauri::State;

use crate::core::error::AppResult;
use crate::core::AppState;

/// Assistant lines looked at, newest first, before giving up (raw lines of old runs may be pruned).
const SCAN_LINES: i64 = 200;

#[derive(Serialize, Clone, Debug, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsage {
    pub run_id: i64,
    /// The CLI model id on that message, e.g. `claude-opus-5-5`.
    pub model: Option<String>,
    pub input_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_creation_tokens: i64,
    pub output_tokens: i64,
}

fn usage_of(run_id: i64, json: &str) -> Option<ContextUsage> {
    let v: Value = serde_json::from_str(json).ok()?;
    if v.get("parent_tool_use_id").and_then(Value::as_str).is_some_and(|s| !s.is_empty()) {
        return None;
    }
    let msg = v.get("message")?;
    let u = msg.get("usage").filter(|u| u.is_object())?;
    let n = |k: &str| u.get(k).and_then(Value::as_i64).unwrap_or(0);
    // A synthetic line (e.g. one wrapping a usage-limit error) reports zeros; it says nothing about the context.
    if n("input_tokens") + n("cache_read_input_tokens") + n("cache_creation_input_tokens") <= 0 {
        return None;
    }
    Some(ContextUsage {
        run_id,
        model: msg.get("model").and_then(Value::as_str).map(str::to_string),
        input_tokens: n("input_tokens"),
        cache_read_tokens: n("cache_read_input_tokens"),
        cache_creation_tokens: n("cache_creation_input_tokens"),
        output_tokens: n("output_tokens"),
    })
}

/// The newest main-agent message usage in the thread; None when no stored line has one.
pub fn latest(c: &Connection, thread_id: &str) -> AppResult<Option<ContextUsage>> {
    let mut st = c.prepare(
        "SELECT e.run_id, e.json FROM agents_events e JOIN agents_runs r ON r.id = e.run_id
         WHERE r.thread_id = ?1 AND e.kind = 'assistant' ORDER BY e.run_id DESC, e.seq DESC LIMIT ?2",
    )?;
    let rows = st.query_map(params![thread_id, SCAN_LINES], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (run_id, json) = row?;
        if let Some(u) = usage_of(run_id, &json) {
            return Ok(Some(u));
        }
    }
    Ok(None)
}

/// Context-window use for the thread details card.
#[tauri::command]
#[specta::specta]
pub async fn agents_thread_context(state: State<'_, AppState>, thread_id: String) -> AppResult<Option<ContextUsage>> {
    state.db.read(move |c| latest(c, &thread_id)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::agents::store::insert_event;

    #[test]
    fn the_newest_main_agent_usage_wins() {
        let c = crate::modules::test_conn();
        crate::modules::agents::testkit::repo_and_thread(&c).unwrap();
        assert_eq!(latest(&c, "t1").unwrap(), None);
        let run = crate::modules::agents::lifecycle::queue_run(&c, "t1", "x").unwrap().run_id;
        let main = r#"{"type":"assistant","message":{"model":"claude-opus-5-5","usage":{"input_tokens":12,"cache_read_input_tokens":40000,"cache_creation_input_tokens":3000,"output_tokens":500}},"parent_tool_use_id":null}"#;
        let sub = r#"{"type":"assistant","message":{"model":"claude-opus-5-5","usage":{"input_tokens":1,"output_tokens":1}},"parent_tool_use_id":"toolu_task"}"#;
        let bare = r#"{"type":"assistant","message":{"content":[]}}"#;
        let zeros = r#"{"type":"assistant","message":{"model":"<synthetic>","usage":{"input_tokens":0,"output_tokens":0}}}"#;
        insert_event(&c, run, 0, "assistant", None, main).unwrap();
        insert_event(&c, run, 1, "assistant", None, sub).unwrap();
        insert_event(&c, run, 2, "assistant", None, bare).unwrap();
        insert_event(&c, run, 3, "assistant", None, zeros).unwrap();
        let u = latest(&c, "t1").unwrap().unwrap();
        assert_eq!((u.run_id, u.input_tokens, u.cache_read_tokens, u.cache_creation_tokens, u.output_tokens), (run, 12, 40_000, 3_000, 500));
        assert_eq!(u.model.as_deref(), Some("claude-opus-5-5"));
    }
}
