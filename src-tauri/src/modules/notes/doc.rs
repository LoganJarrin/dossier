//! The BlockNote document as Rust sees it: its plain-text projection (what
//! search indexes) and adding blocks to it. Rust derives the plain text from
//! the content itself, so search can never disagree with what is stored.

use serde_json::Value;

use crate::core::error::{AppError, AppResult};

/// Text of inline content: text items, and the text inside links.
fn inline_text(items: &[Value], out: &mut String) {
    for i in items {
        if let Some(t) = i.get("text").and_then(Value::as_str) {
            out.push_str(t);
        }
        if let Some(inner) = i.get("content").and_then(Value::as_array) {
            inline_text(inner, out);
        }
    }
}

/// One line per block (a table gives one line per cell), then its children.
fn block_lines(b: &Value, out: &mut Vec<String>) {
    match b.get("content") {
        Some(Value::Array(items)) => {
            let mut line = String::new();
            inline_text(items, &mut line);
            if !line.trim().is_empty() {
                out.push(line);
            }
        }
        Some(Value::Object(table)) => {
            let cells = table.get("rows").and_then(Value::as_array).into_iter().flatten().flat_map(|row| {
                row.get("cells").and_then(Value::as_array).cloned().unwrap_or_default()
            });
            for cell in cells {
                let mut line = String::new();
                match &cell {
                    Value::Array(items) => inline_text(items, &mut line),
                    other => inline_text(other.get("content").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]), &mut line),
                }
                if !line.trim().is_empty() {
                    out.push(line);
                }
            }
        }
        _ => {}
    }
    for child in b.get("children").and_then(Value::as_array).into_iter().flatten() {
        block_lines(child, out);
    }
}

/// The plain text of a document, one line per block with text.
pub fn plain_text_of(blocks: &[Value]) -> String {
    let mut lines = Vec::new();
    for b in blocks {
        block_lines(b, &mut lines);
    }
    lines.join("\n")
}

/// Parse `content_json` as a list of blocks; an empty string is an empty document.
pub fn parse(content_json: &str) -> AppResult<Vec<Value>> {
    match content_json.trim() {
        "" => Ok(Vec::new()),
        s => serde_json::from_str::<Value>(s)?
            .as_array()
            .cloned()
            .ok_or_else(|| AppError::invalid("Page content must be a JSON array of blocks.")),
    }
}

pub fn plain_text(content_json: &str) -> AppResult<String> {
    Ok(plain_text_of(&parse(content_json)?))
}

fn is_empty_paragraph(b: &Value) -> bool {
    b.get("type").and_then(Value::as_str) == Some("paragraph")
        && b.get("content").and_then(Value::as_array).is_none_or(|c| c.is_empty())
        && b.get("children").and_then(Value::as_array).is_none_or(|c| c.is_empty())
}

/// `content_json` with `blocks` added before BlockNote's trailing empty
/// paragraph, so the editor's caret line stays last.
pub fn with_blocks(content_json: &str, blocks: &[Value]) -> AppResult<String> {
    let mut doc = parse(content_json)?;
    let at = if doc.last().is_some_and(is_empty_paragraph) { doc.len() - 1 } else { doc.len() };
    doc.splice(at..at, blocks.iter().cloned());
    Ok(serde_json::to_string(&doc)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_covers_links_tables_and_children() {
        let doc = r#"[
          {"type":"paragraph","content":[{"type":"text","text":"See "},{"type":"link","href":"x","content":[{"type":"text","text":"Plan"}]}],
           "children":[{"type":"bulletListItem","content":[{"type":"text","text":"child"}],"children":[]}]},
          {"type":"paragraph","content":[],"children":[]},
          {"type":"table","content":{"type":"tableContent","rows":[{"cells":[[{"type":"text","text":"a"}],{"type":"tableCell","content":[{"type":"text","text":"b"}]}]}]}}
        ]"#;
        assert_eq!(plain_text(doc).unwrap(), "See Plan\nchild\na\nb");
        assert_eq!(plain_text("").unwrap(), "");
        assert!(plain_text("{}").is_err());
    }
}
