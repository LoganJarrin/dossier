//! Typed transcript items folded from stream lines: what the transcript
//! shows, kept up to date in place (a tool's result updates its tool row)
//! instead of re-parsing every raw line. The fold is pure and stateless:
//! item ids and ordinals come from the event seq, so the live path and the
//! backfill of old runs produce the same rows. It covers exactly what the
//! transcript renders today (user input, session start, assistant text and
//! tool calls with their results, path-guard notes, the final result);
//! grouping adjacent tools or text is left to the UI.

use serde::Serialize;
use serde_json::Value;

use super::event_cap::{self, TEXT_CAP};

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    UserMessage,
    AssistantText,
    Thinking,
    /// A tool call; its result is merged in when it arrives.
    Tool,
    /// A TodoWrite call: `input_json` holds `{todos}`.
    TodoList,
    /// Session start or a path-guard note; the line to show is in `text`.
    SystemNote,
    /// The run's final result: `input_json` holds `{subtype, costUsd, numTurns, durationMs}`.
    Result,
}

impl ItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ItemKind::UserMessage => "user_message",
            ItemKind::AssistantText => "assistant_text",
            ItemKind::Thinking => "thinking",
            ItemKind::Tool => "tool",
            ItemKind::TodoList => "todo_list",
            ItemKind::SystemNote => "system_note",
            ItemKind::Result => "result",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "user_message" => ItemKind::UserMessage,
            "assistant_text" => ItemKind::AssistantText,
            "thinking" => ItemKind::Thinking,
            "tool" => ItemKind::Tool,
            "todo_list" => ItemKind::TodoList,
            "system_note" => ItemKind::SystemNote,
            "result" => ItemKind::Result,
            _ => return None,
        })
    }
}

/// A new or replaced item (everything but a tool's result).
#[derive(Debug, Clone, PartialEq)]
pub struct NewItem {
    pub item_id: String,
    pub ordinal: i64,
    pub kind: ItemKind,
    /// user_message: prompt | follow_up | auto_resume; tool/todo_list: running |
    /// done | error; system_note: init | blocked | stopped; result: the CLI's subtype;
    /// otherwise done.
    pub status: String,
    pub text: Option<String>,
    pub tool_name: Option<String>,
    pub input_json: Option<String>,
    pub is_error: bool,
    /// The Task/Agent tool call whose subagent made this item; None for the main agent.
    pub parent_tool_use_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ItemChange {
    Upsert(NewItem),
    /// A `tool_result` for tool call `item_id` (a result for a call never seen changes nothing, as in the transcript).
    ToolResult { item_id: String, result: String, result_bytes: i64, is_error: bool },
}

/// Longest ExitPlanMode plan kept whole, in bytes.
const PLAN_CAP: usize = 64 * 1024;

/// Blocks per line that get their own ordinal; later blocks share the last one.
const BLOCKS_PER_LINE: i64 = 1000;

fn ordinal(seq: i64, block: usize) -> i64 {
    seq * BLOCKS_PER_LINE + (block as i64).min(BLOCKS_PER_LINE - 1)
}

fn block_id(seq: i64, block: usize) -> String {
    format!("{seq}.{block}")
}

fn str_of<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn note(seq: i64, status: &str, text: String, tool_name: Option<String>) -> ItemChange {
    ItemChange::Upsert(NewItem {
        item_id: block_id(seq, 0),
        ordinal: ordinal(seq, 0),
        kind: ItemKind::SystemNote,
        status: status.into(),
        text: Some(text),
        tool_name,
        input_json: None,
        is_error: false,
        parent_tool_use_id: None,
    })
}

/// The item changes one stored line makes. `raw` is the full (uncapped) line.
pub fn fold_raw(seq: i64, kind: &str, subtype: Option<&str>, raw: &str) -> Vec<ItemChange> {
    if !matches!(kind, "user_input" | "system" | "assistant" | "user" | "guard" | "result") || (kind == "system" && subtype != Some("init")) {
        return Vec::new();
    }
    match serde_json::from_str::<Value>(raw) {
        Ok(v) => fold_line(seq, kind, subtype, &v),
        Err(_) => Vec::new(),
    }
}

pub fn fold_line(seq: i64, kind: &str, subtype: Option<&str>, v: &Value) -> Vec<ItemChange> {
    match (kind, subtype) {
        ("user_input", _) => vec![ItemChange::Upsert(NewItem {
            item_id: block_id(seq, 0),
            ordinal: ordinal(seq, 0),
            kind: ItemKind::UserMessage,
            status: subtype.unwrap_or("prompt").into(),
            text: Some(str_of(v, "text").unwrap_or("").to_string()),
            tool_name: None,
            input_json: None,
            is_error: false,
            parent_tool_use_id: None,
        })],
        ("system", Some("init")) => vec![note(seq, "init", format!("Session started · {}", str_of(v, "model").unwrap_or("")), None)],
        ("assistant", _) => with_parent(fold_assistant(seq, v), v),
        ("user", _) => fold_tool_results(v),
        ("guard", _) => {
            let status = if subtype == Some("unguarded") { "stopped" } else { "blocked" };
            vec![note(seq, status, guard_text(subtype, v), str_of(v, "tool").map(str::to_string))]
        }
        ("result", _) => vec![fold_result(seq, v)],
        _ => Vec::new(),
    }
}

/// Items from a subagent's line (one with `parent_tool_use_id`) record the Task call that spawned it.
fn with_parent(mut changes: Vec<ItemChange>, v: &Value) -> Vec<ItemChange> {
    let Some(parent) = str_of(v, "parent_tool_use_id").filter(|s| !s.is_empty()) else { return changes };
    for ch in &mut changes {
        if let ItemChange::Upsert(n) = ch {
            n.parent_tool_use_id = Some(parent.to_string());
        }
    }
    changes
}

fn fold_assistant(seq: i64, v: &Value) -> Vec<ItemChange> {
    let content = &v["message"]["content"];
    if let Some(t) = content.as_str() {
        return text_item(seq, 0, ItemKind::AssistantText, t).into_iter().collect();
    }
    let Some(blocks) = content.as_array() else { return Vec::new() };
    blocks
        .iter()
        .enumerate()
        .filter_map(|(i, b)| match str_of(b, "type") {
            Some("text") => text_item(seq, i, ItemKind::AssistantText, str_of(b, "text").unwrap_or("")),
            Some("thinking") => text_item(seq, i, ItemKind::Thinking, str_of(b, "thinking").unwrap_or("")),
            Some("tool_use") => Some(tool_item(seq, i, b)),
            _ => None,
        })
        .collect()
}

/// Blank text is skipped, as the transcript skips it.
fn text_item(seq: i64, block: usize, kind: ItemKind, text: &str) -> Option<ItemChange> {
    (!text.trim().is_empty()).then(|| {
        ItemChange::Upsert(NewItem {
            item_id: block_id(seq, block),
            ordinal: ordinal(seq, block),
            kind,
            status: "done".into(),
            text: Some(text.to_string()),
            tool_name: None,
            input_json: None,
            is_error: false,
            parent_tool_use_id: None,
        })
    })
}

fn tool_item(seq: i64, block: usize, b: &Value) -> ItemChange {
    let name = str_of(b, "name").unwrap_or("?").to_string();
    let id = str_of(b, "id").filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| block_id(seq, block));
    let mut input = b.get("input").cloned().unwrap_or_else(|| Value::Object(Default::default()));
    // A plan is read whole on its card, so it gets more room than other inputs.
    event_cap::cap_strings(&mut input, if name == "ExitPlanMode" { PLAN_CAP } else { TEXT_CAP });
    ItemChange::Upsert(NewItem {
        item_id: id,
        ordinal: ordinal(seq, block),
        kind: if name == "TodoWrite" { ItemKind::TodoList } else { ItemKind::Tool },
        status: "running".into(),
        text: None,
        tool_name: Some(name),
        input_json: Some(input.to_string()),
        is_error: false,
        parent_tool_use_id: None,
    })
}

/// A tool result's text as the transcript shows it: a string as is, text
/// blocks joined by newlines (other blocks, e.g. images, as empty lines),
/// anything else as JSON.
pub fn result_text(content: &Value) -> String {
    match content {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(|b| match b.get("text") {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Null) | None => String::new(),
                Some(other) => other.to_string(),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        other => other.to_string(),
    }
}

fn fold_tool_results(v: &Value) -> Vec<ItemChange> {
    let Some(blocks) = v["message"]["content"].as_array() else { return Vec::new() };
    blocks
        .iter()
        .filter(|b| str_of(b, "type") == Some("tool_result"))
        .filter_map(|b| {
            let id = str_of(b, "tool_use_id").filter(|s| !s.is_empty())?;
            let text = result_text(b.get("content").unwrap_or(&Value::Null));
            Some(ItemChange::ToolResult {
                item_id: id.to_string(),
                result_bytes: text.len() as i64,
                result: event_cap::capped(&text, TEXT_CAP),
                is_error: b.get("is_error").and_then(Value::as_bool).unwrap_or(false),
            })
        })
        .collect()
}

/// "Blocked: Read ~/.zshrc — outside the worktree", as the transcript words a path-guard event.
pub fn guard_text(subtype: Option<&str>, v: &Value) -> String {
    if subtype == Some("unguarded") {
        return format!("Stopped: {}", str_of(v, "message").unwrap_or("the path guard was not consulted"));
    }
    let target = str_of(v, "target").filter(|t| !t.is_empty()).map(|t| format!(" {t}")).unwrap_or_default();
    format!("Blocked: {}{target} — {}", str_of(v, "tool").unwrap_or("tool"), str_of(v, "reason").unwrap_or("outside the worktree"))
}

fn fold_result(seq: i64, v: &Value) -> ItemChange {
    let subtype = str_of(v, "subtype").unwrap_or("");
    let ok = !v.get("is_error").and_then(Value::as_bool).unwrap_or(false) && subtype == "success";
    let meta = serde_json::json!({
        "subtype": subtype,
        "costUsd": v.get("total_cost_usd").and_then(Value::as_f64),
        "numTurns": v.get("num_turns").and_then(Value::as_i64),
        "durationMs": v.get("duration_ms").and_then(Value::as_i64),
    });
    ItemChange::Upsert(NewItem {
        item_id: block_id(seq, 0),
        ordinal: ordinal(seq, 0),
        kind: ItemKind::Result,
        status: subtype.to_string(),
        text: None,
        tool_name: None,
        input_json: Some(meta.to_string()),
        is_error: !ok,
        parent_tool_use_id: None,
    })
}

#[cfg(test)]
#[path = "items_tests.rs"]
mod tests;
