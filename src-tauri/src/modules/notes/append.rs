//! Appending BlockNote blocks to a page from other modules (study's tutor
//! log and quick capture write to the daily note). The content goes through
//! `pages::update`, which derives the plain text, so validation and search
//! stay in step with edits made in the editor.

use rusqlite::Connection;
use serde_json::{json, Value};

use super::pages::{self, PagePatch};
use super::{doc, targets};
use crate::core::error::AppResult;

const DEFAULT_PROPS: [(&str, &str); 3] =
    [("textColor", "default"), ("backgroundColor", "default"), ("textAlignment", "left")];

fn block(kind: &str, text: &str, extra: &[(&str, Value)]) -> Value {
    let mut props = serde_json::Map::new();
    for (k, v) in DEFAULT_PROPS {
        props.insert(k.into(), Value::from(v));
    }
    for (k, v) in extra {
        props.insert((*k).into(), v.clone());
    }
    json!({
        "id": uuid::Uuid::new_v4().to_string(),
        "type": kind,
        "props": props,
        "content": [{ "type": "text", "text": text, "styles": {} }],
        "children": []
    })
}

pub fn heading(text: &str, level: u8) -> Value {
    block("heading", text, &[("level", json!(level.clamp(1, 3)))])
}

pub fn paragraph(text: &str) -> Value {
    block("paragraph", text, &[])
}

pub fn bullet(text: &str) -> Value {
    block("bulletListItem", text, &[])
}

pub fn check_item(text: &str, checked: bool) -> Value {
    block("checkListItem", text, &[("checked", json!(checked))])
}

/// Append `blocks` to a live page.
pub fn append_blocks(conn: &Connection, page_id: &str, blocks: &[Value]) -> AppResult<()> {
    if blocks.is_empty() {
        return Ok(());
    }
    let page = pages::get(conn, page_id)?;
    let patch = PagePatch { content_json: Some(doc::with_blocks(&page.content_json, blocks)?), ..Default::default() };
    pages::update(conn, page_id, patch)?;
    Ok(())
}

/// Append `blocks` to the daily note for `day` (`YYYY-MM-DD`), creating it if
/// needed. Returns the page id.
pub fn append_to_daily(conn: &Connection, day: &str, blocks: &[Value]) -> AppResult<String> {
    let page = targets::daily(conn, day)?;
    append_blocks(conn, &page.meta.id, blocks)?;
    Ok(page.meta.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_before_the_trailing_empty_paragraph_and_updates_plain_text() {
        let db = crate::modules::test_db();
        db.with(|c| {
            let id = append_to_daily(c, "2026-10-13", &[heading("Tutor · Physics (14:05)", 3), bullet("SAT: math 0")])?;
            let empty = r#"[{"id":"x","type":"paragraph","props":{},"content":[],"children":[]}]"#;
            let page = pages::get(c, &id)?;
            let with_tail = doc::with_blocks(empty, &[paragraph("a")])?;
            assert!(with_tail.find("\"a\"").unwrap() < with_tail.find("\"x\"").unwrap());
            let doc: Vec<Value> = serde_json::from_str(&page.content_json)?;
            assert_eq!(doc.len(), 2);
            assert_eq!(doc[0]["type"], "heading");
            assert_eq!(doc[0]["props"]["level"], 3);
            append_blocks(c, &id, &[check_item("Physics retry: box", false)])?;
            let plain: String = c.query_row("SELECT plain_text FROM notes_pages WHERE id = ?1", [&id], |r| r.get(0))?;
            assert_eq!(plain, "Tutor · Physics (14:05)\nSAT: math 0\nPhysics retry: box");
            let doc: Vec<Value> = serde_json::from_str(&pages::get(c, &id)?.content_json)?;
            assert_eq!(doc[2]["type"], "checkListItem");
            assert_eq!(doc[2]["props"]["checked"], false);
            assert_eq!(append_to_daily(c, "2026-10-13", &[])?, id, "the same daily page is reused");
            Ok(())
        })
        .unwrap();
    }
}
