use rusqlite::Connection;

use super::*;
use crate::modules::agents::items::{fold_raw, NewItem};
use crate::modules::agents::testkit::STREAM_RUN;

fn run(c: &Connection) -> i64 {
    crate::modules::agents::testkit::repo_and_thread(c).unwrap();
    crate::modules::agents::lifecycle::queue_run(c, "t1", "x").unwrap().run_id
}

fn apply_all(c: &Connection, run_id: i64) -> Vec<Item> {
    let mut emitted = Vec::new();
    for (seq, (k, st, raw)) in STREAM_RUN.iter().enumerate() {
        emitted.extend(apply(c, run_id, &fold_raw(seq as i64, k, *st, raw)).unwrap());
    }
    emitted
}

fn text_item(id: &str, ordinal: i64) -> ItemChange {
    ItemChange::Upsert(NewItem {
        item_id: id.into(),
        ordinal,
        kind: ItemKind::AssistantText,
        status: "done".into(),
        text: Some(id.into()),
        tool_name: None,
        input_json: None,
        is_error: false,
        parent_tool_use_id: None,
    })
}

#[test]
fn a_tool_result_updates_its_tool_row_in_place() {
    let c = crate::modules::test_conn();
    let id = run(&c);
    let emitted = apply_all(&c, id);
    let all = page(&c, id, None, 100).unwrap();
    assert!(!all.has_more);
    let kinds: Vec<&str> = all.items.iter().map(|i| i.kind.as_str()).collect();
    assert_eq!(
        kinds,
        ["user_message", "system_note", "assistant_text", "tool", "todo_list", "tool", "system_note", "user_message", "assistant_text", "result"]
    );
    let read = &all.items[3];
    assert_eq!((read.item_id.as_str(), read.status.as_str(), read.tool_name.as_deref()), ("toolu_read", "done", Some("Read")));
    assert!(read.result_head.as_deref().unwrap().starts_with("1\timport"));
    let bash = &all.items[5];
    assert!(bash.is_error && bash.status == "error");
    assert_eq!(all.items[4].status, "done", "a TodoWrite result updates the todo_list row");
    // Each tool row is emitted twice: once running, once with its result.
    assert_eq!(emitted.iter().filter(|i| i.item_id == "toolu_read").map(|i| i.status.as_str()).collect::<Vec<_>>(), ["running", "done"]);
    assert_eq!(emitted.len(), 13);
}

#[test]
fn a_line_and_its_items_are_stored_together() {
    let mut c = crate::modules::test_conn();
    let id = run(&c);
    let (k, st, raw) = STREAM_RUN[0];
    let items = record_line(&mut c, id, 0, k, st, raw, &fold_raw(0, k, st, raw)).unwrap();
    assert_eq!(items[0].text.as_deref(), Some("Fix the failing test"));
    let events: i64 = c.query_row("SELECT COUNT(*) FROM agents_events WHERE run_id = ?1", [id], |r| r.get(0)).unwrap();
    assert_eq!(events, 1);
    assert!(record_line(&mut c, id, 0, k, st, raw, &[]).is_err(), "a duplicate seq fails");
    assert_eq!(page(&c, id, None, 10).unwrap().items.len(), 1);
}

#[test]
fn results_for_unknown_calls_change_nothing() {
    let c = crate::modules::test_conn();
    let id = run(&c);
    let orphan = ItemChange::ToolResult { item_id: "toolu_gone".into(), result: "x".into(), result_bytes: 1, is_error: false };
    assert!(apply(&c, id, &[orphan]).unwrap().is_empty());
    assert!(page(&c, id, None, 10).unwrap().items.is_empty());
}

#[test]
fn page_returns_the_newest_before_the_cursor_oldest_first() {
    let c = crate::modules::test_conn();
    let id = run(&c);
    let changes: Vec<ItemChange> = (0..7).map(|i| text_item(&format!("{i}.0"), i * 1000)).collect();
    apply(&c, id, &changes).unwrap();
    let ids = |p: &ItemsPage| p.items.iter().map(|i| i.item_id.clone()).collect::<Vec<_>>();

    let newest = page(&c, id, None, 3).unwrap();
    assert_eq!(ids(&newest), ["4.0", "5.0", "6.0"]);
    assert!(newest.has_more);
    let before = page(&c, id, Some(newest.items[0].ordinal), 3).unwrap();
    assert_eq!(ids(&before), ["1.0", "2.0", "3.0"]);
    assert!(before.has_more);
    let first = page(&c, id, Some(before.items[0].ordinal), 3).unwrap();
    assert_eq!(ids(&first), ["0.0"]);
    assert!(!first.has_more);
    let exact = page(&c, id, Some(3000), 3).unwrap();
    assert_eq!(ids(&exact), ["0.0", "1.0", "2.0"]);
    assert!(!exact.has_more, "exactly `limit` older items left");
    assert_eq!(page(&c, id, None, 0).unwrap().items.len(), 1, "limit is at least 1");
    assert!(page(&c, 999, None, 10).unwrap().items.is_empty());
}

#[test]
fn page_sends_a_result_head_and_the_full_result_on_request() {
    let c = crate::modules::test_conn();
    let id = run(&c);
    let tool = ItemChange::Upsert(NewItem {
        item_id: "t1".into(),
        ordinal: 1000,
        kind: ItemKind::Tool,
        status: "running".into(),
        text: None,
        tool_name: Some("Bash".into()),
        input_json: Some(r#"{"command":"ls"}"#.into()),
        is_error: false,
        parent_tool_use_id: None,
    });
    let body = "é".repeat(3000);
    let done = ItemChange::ToolResult { item_id: "t1".into(), result: body.clone(), result_bytes: 50_000, is_error: false };
    let emitted = apply(&c, id, &[tool, done]).unwrap();
    assert_eq!(emitted.len(), 1, "one item touched twice is emitted once");
    let item = &page(&c, id, None, 10).unwrap().items[0];
    assert_eq!(item.result_head.as_deref().unwrap().chars().count(), RESULT_HEAD_CHARS as usize);
    assert_eq!(item.result_bytes, Some(50_000));
    assert_eq!(emitted[0], *item);
    assert_eq!(result(&c, id, "t1").unwrap(), body);
    assert!(matches!(result(&c, id, "nope"), Err(AppError::NotFound(_))));
}

#[test]
fn a_repeated_upsert_keeps_ordinal_and_result() {
    let c = crate::modules::test_conn();
    let id = run(&c);
    apply(&c, id, &[text_item("t", 5000)]).unwrap();
    apply(&c, id, &[ItemChange::ToolResult { item_id: "t".into(), result: "r".into(), result_bytes: 1, is_error: true }]).unwrap();
    let again = apply(&c, id, &[text_item("t", 9000)]).unwrap();
    assert_eq!((again[0].ordinal, again[0].status.as_str(), again[0].is_error), (5000, "error", true));
    assert_eq!(result(&c, id, "t").unwrap(), "r");
}

#[test]
fn a_subagent_item_is_stored_with_its_parent_call() {
    let c = crate::modules::test_conn();
    let id = run(&c);
    let raw = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_sub","name":"Read","input":{"file_path":"a"}}]},"parent_tool_use_id":"toolu_task"}"#;
    apply(&c, id, &fold_raw(4, "assistant", None, raw)).unwrap();
    apply(&c, id, &[text_item("5.0", 5000)]).unwrap();
    let items = page(&c, id, None, 10).unwrap().items;
    assert_eq!(items[0].parent_tool_use_id.as_deref(), Some("toolu_task"));
    assert_eq!(items[1].parent_tool_use_id, None);
}
