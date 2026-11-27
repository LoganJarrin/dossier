use serde_json::{json, Value};

use super::*;
use crate::modules::agents::testkit::STREAM_RUN as RUN;

fn fold_all(lines: &[(&str, Option<&str>, &str)]) -> Vec<ItemChange> {
    lines.iter().enumerate().flat_map(|(seq, (k, st, raw))| fold_raw(seq as i64, k, *st, raw)).collect()
}

fn upsert(ch: &ItemChange) -> &NewItem {
    match ch {
        ItemChange::Upsert(n) => n,
        other => panic!("expected an upsert, got {other:?}"),
    }
}

#[test]
fn a_run_folds_into_what_the_transcript_shows() {
    let changes = fold_all(RUN);
    let summary: Vec<String> = changes
        .iter()
        .map(|c| match c {
            ItemChange::Upsert(n) => format!("{}:{}", n.kind.as_str(), n.item_id),
            ItemChange::ToolResult { item_id, .. } => format!("result:{item_id}"),
        })
        .collect();
    assert_eq!(
        summary,
        [
            "user_message:0.0",
            "system_note:3.0",
            "assistant_text:6.0",
            "tool:toolu_read",
            "result:toolu_read",
            "todo_list:toolu_todo",
            "result:toolu_todo",
            "tool:toolu_bash",
            "system_note:13.0",
            "result:toolu_bash",
            "user_message:15.0",
            "assistant_text:17.0",
            "result:18.0",
        ]
    );
    assert_eq!(upsert(&changes[0]).text.as_deref(), Some("Fix the failing test"));
    assert_eq!(upsert(&changes[0]).status, "prompt");
    assert_eq!(upsert(&changes[1]).text.as_deref(), Some("Session started · claude-opus-5-5"));
    assert_eq!(upsert(&changes[1]).status, "init");
    assert_eq!(upsert(&changes[10]).status, "follow_up");
}

#[test]
fn ordinals_follow_seq_and_block() {
    let changes = fold_all(RUN);
    let ords: Vec<i64> = changes.iter().filter_map(|c| match c { ItemChange::Upsert(n) => Some(n.ordinal), _ => None }).collect();
    assert!(ords.windows(2).all(|w| w[0] < w[1]), "{ords:?}");
    assert_eq!(upsert(&changes[3]).ordinal, 7_000);
    let multi = json!({"message": {"content": [{"type": "text", "text": "a"}, {"type": "tool_use", "id": "t9", "name": "Grep", "input": {"pattern": "x"}}]}});
    let ch = fold_line(42, "assistant", None, &multi);
    assert_eq!((upsert(&ch[0]).ordinal, upsert(&ch[1]).ordinal), (42_000, 42_001));
    assert_eq!((upsert(&ch[0]).item_id.as_str(), upsert(&ch[1]).item_id.as_str()), ("42.0", "t9"));
}

#[test]
fn tool_calls_carry_name_and_input_and_results_carry_size_and_error() {
    let changes = fold_all(RUN);
    let read = upsert(&changes[3]);
    assert_eq!((read.tool_name.as_deref(), read.status.as_str()), (Some("Read"), "running"));
    let input: Value = serde_json::from_str(read.input_json.as_deref().unwrap()).unwrap();
    assert_eq!(input["file_path"], "/w/wt/src/a.test.ts");
    match &changes[4] {
        ItemChange::ToolResult { result, result_bytes, is_error, .. } => {
            assert!(result.starts_with("1\timport"));
            assert_eq!(*result_bytes, result.len() as i64);
            assert!(!is_error);
        }
        other => panic!("{other:?}"),
    }
    match &changes[9] {
        ItemChange::ToolResult { is_error, .. } => assert!(is_error),
        other => panic!("{other:?}"),
    }
    let todo: Value = serde_json::from_str(upsert(&changes[5]).input_json.as_deref().unwrap()).unwrap();
    assert_eq!(todo["todos"][0]["status"], "in_progress");
}

#[test]
fn huge_results_and_inputs_are_capped_but_keep_their_size() {
    let body = "line\n".repeat(10_000);
    let raw = json!({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": [{"type": "text", "text": body}, {"type": "image", "source": {"data": "AAAA"}}]}]}}).to_string();
    match &fold_raw(5, "user", None, &raw)[0] {
        ItemChange::ToolResult { result, result_bytes, .. } => {
            assert_eq!(*result_bytes, (body.len() + 1) as i64, "text blocks joined, the image as an empty line");
            assert!(result.len() <= TEXT_CAP && result.contains("bytes truncated"));
        }
        other => panic!("{other:?}"),
    }
    let write = json!({"message": {"content": [{"type": "tool_use", "id": "w1", "name": "Write", "input": {"file_path": "/w/a", "content": "x".repeat(50_000)}}]}});
    let input: Value = serde_json::from_str(upsert(&fold_line(1, "assistant", None, &write)[0]).input_json.as_deref().unwrap()).unwrap();
    assert_eq!(input["file_path"], "/w/a");
    assert!(input["content"].as_str().unwrap().len() <= TEXT_CAP);
}

#[test]
fn guard_and_result_lines_read_as_the_transcript_words_them() {
    let changes = fold_all(RUN);
    let blocked = upsert(&changes[8]);
    assert_eq!(blocked.text.as_deref(), Some("Blocked: Bash ~/.zshrc — outside the worktree"));
    assert_eq!((blocked.status.as_str(), blocked.tool_name.as_deref()), ("blocked", Some("Bash")));
    let stopped = fold_line(3, "guard", Some("unguarded"), &json!({"tool": "Read", "toolUseId": "t", "message": "the guard was skipped"}));
    assert_eq!(upsert(&stopped[0]).text.as_deref(), Some("Stopped: the guard was skipped"));
    assert_eq!(upsert(&stopped[0]).status, "stopped");
    assert_eq!(guard_text(Some("blocked"), &json!({})), "Blocked: tool — outside the worktree");

    let result = upsert(&changes[12]);
    assert!(!result.is_error);
    assert_eq!(result.status, "success");
    let meta: Value = serde_json::from_str(result.input_json.as_deref().unwrap()).unwrap();
    assert_eq!((meta["costUsd"].as_f64(), meta["numTurns"].as_i64(), meta["durationMs"].as_i64()), (Some(1.5), Some(7), Some(125_000)));
    let failed = fold_line(1, "result", Some("error_during_execution"), &json!({"type": "result", "subtype": "error_during_execution", "is_error": true}));
    assert!(upsert(&failed[0]).is_error);
    let limited = fold_line(1, "result", Some("success"), &json!({"type": "result", "subtype": "success", "is_error": true}));
    assert!(upsert(&limited[0]).is_error, "an error result reads as ended, not finished");
}

#[test]
fn quiet_lines_and_blank_blocks_make_no_items() {
    for (k, st, raw) in [
        ("system", Some("hook_response"), r#"{"type":"system","subtype":"hook_response","output":"x"}"#),
        ("system", Some("thinking_tokens"), r#"{"type":"system","subtype":"thinking_tokens"}"#),
        ("rate_limit_event", None, r#"{"type":"rate_limit_event"}"#),
        ("control_request", Some("can_use_tool"), r#"{"type":"control_request"}"#),
        ("user", None, r#"{"type":"user","message":{"role":"user","content":"plain"}}"#),
        ("assistant", None, r#"{"type":"assistant","message":{"content":[{"type":"text","text":"  \n"},{"type":"thinking","thinking":""}]}}"#),
        ("assistant", None, "not json"),
    ] {
        assert!(fold_raw(1, k, st, raw).is_empty(), "{k} {st:?}");
    }
    let thought = fold_line(2, "assistant", None, &json!({"message": {"content": [{"type": "thinking", "thinking": "Check the import first."}]}}));
    assert_eq!(upsert(&thought[0]).kind, ItemKind::Thinking);
}

#[test]
fn kinds_round_trip_through_text() {
    for k in [ItemKind::UserMessage, ItemKind::AssistantText, ItemKind::Thinking, ItemKind::Tool, ItemKind::TodoList, ItemKind::SystemNote, ItemKind::Result] {
        assert_eq!(ItemKind::parse(k.as_str()), Some(k));
    }
    assert_eq!(ItemKind::parse("nope"), None);
}

#[test]
fn subagent_items_record_the_task_call_that_spawned_them() {
    let task = json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "toolu_task", "name": "Task", "input": {"description": "Find the flaky test", "prompt": "Look", "subagent_type": "general-purpose"}}]}, "parent_tool_use_id": null});
    let main = fold_line(1, "assistant", None, &task);
    assert_eq!(upsert(&main[0]).parent_tool_use_id, None);
    let sub = json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "Searching."}, {"type": "tool_use", "id": "toolu_sub_grep", "name": "Grep", "input": {"pattern": "flaky"}}]}, "parent_tool_use_id": "toolu_task"});
    let raw = sub.to_string();
    let ch = fold_raw(2, "assistant", None, &raw);
    assert_eq!(ch.len(), 2);
    for c in &ch {
        assert_eq!(upsert(c).parent_tool_use_id.as_deref(), Some("toolu_task"));
    }
    assert_eq!(upsert(&ch[1]).item_id, "toolu_sub_grep");
    let blank = json!({"message": {"content": [{"type": "text", "text": "x"}]}, "parent_tool_use_id": ""});
    assert_eq!(upsert(&fold_line(3, "assistant", None, &blank)[0]).parent_tool_use_id, None);
}

#[test]
fn a_plan_keeps_more_room_than_other_inputs() {
    let plan = "step\n".repeat(4_000);
    let v = json!({"message": {"content": [{"type": "tool_use", "id": "p1", "name": "ExitPlanMode", "input": {"plan": plan}}]}});
    let input: Value = serde_json::from_str(upsert(&fold_line(1, "assistant", None, &v)[0]).input_json.as_deref().unwrap()).unwrap();
    assert_eq!(input["plan"].as_str().unwrap(), plan);
}
