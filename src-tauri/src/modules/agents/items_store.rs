//! The `agents_items` table: typed transcript items (see `items`), written
//! in the same transaction as the raw event they come from, paged newest
//! first without result bodies, and one body fetched on demand.

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;

use super::items::{ItemChange, ItemKind};

/// `result` holds the stored tool output (already capped to about 8 KB by
/// `event_cap`); `result_bytes` is the output's size before capping.
pub const ITEMS_020: &str = "CREATE TABLE agents_items (
        run_id INTEGER NOT NULL REFERENCES agents_runs(id) ON DELETE CASCADE,
        item_id TEXT NOT NULL,
        ordinal INTEGER NOT NULL,
        kind TEXT NOT NULL,
        status TEXT NOT NULL,
        text TEXT,
        tool_name TEXT,
        input_json TEXT,
        result TEXT,
        result_bytes INTEGER,
        is_error INTEGER NOT NULL DEFAULT 0,
        updated_at TEXT NOT NULL,
        PRIMARY KEY (run_id, item_id)
      );
      CREATE INDEX agents_items_order ON agents_items(run_id, ordinal);";

/// The Task/Agent call a subagent's item belongs to (older rows stay NULL),
/// and the tool call a permission prompt is about, so a prompt raised by a
/// subagent can name it.
pub const ITEM_PARENT_025: &str = "ALTER TABLE agents_items ADD COLUMN parent_tool_use_id TEXT;
      ALTER TABLE agents_permission_requests ADD COLUMN tool_use_id TEXT;";

/// Characters of a tool result sent with an item; the rest comes from `agents_item_result`.
pub const RESULT_HEAD_CHARS: i64 = 1024;

/// One transcript item without its full result body.
#[derive(Serialize, Clone, Debug, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub run_id: i64,
    pub item_id: String,
    /// Sort key within the run (event seq × 1000 + block).
    pub ordinal: i64,
    pub kind: ItemKind,
    pub status: String,
    pub text: Option<String>,
    pub tool_name: Option<String>,
    pub input_json: Option<String>,
    /// The first ~1 KB of the tool result.
    pub result_head: Option<String>,
    /// The tool result's full size in bytes, before any cap.
    pub result_bytes: Option<i64>,
    pub is_error: bool,
    pub updated_at: String,
    /// The Task/Agent tool call whose subagent made this item; null for the main agent.
    pub parent_tool_use_id: Option<String>,
}

#[derive(Serialize, Clone, Debug, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ItemsPage {
    /// Oldest first.
    pub items: Vec<Item>,
    /// Older items exist before the first one.
    pub has_more: bool,
}

/// A transcript item was added or changed.
#[derive(Serialize, Clone, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "agents://item-changed")]
#[serde(rename_all = "camelCase")]
pub struct AgentsItemChanged {
    pub thread_id: String,
    pub run_id: i64,
    pub item: Item,
}

fn item_cols() -> String {
    format!("run_id, item_id, ordinal, kind, status, text, tool_name, input_json, substr(result, 1, {RESULT_HEAD_CHARS}), result_bytes, is_error, updated_at, parent_tool_use_id")
}

fn item_from_row(r: &Row) -> rusqlite::Result<Item> {
    let kind: String = r.get(3)?;
    Ok(Item {
        run_id: r.get(0)?,
        item_id: r.get(1)?,
        ordinal: r.get(2)?,
        kind: ItemKind::parse(&kind).unwrap_or(ItemKind::SystemNote),
        status: r.get(4)?,
        text: r.get(5)?,
        tool_name: r.get(6)?,
        input_json: r.get(7)?,
        result_head: r.get(8)?,
        result_bytes: r.get(9)?,
        is_error: r.get::<_, i64>(10)? != 0,
        updated_at: r.get(11)?,
        parent_tool_use_id: r.get(12)?,
    })
}

/// Apply one line's changes; returns the items as they now stand, in change order.
pub fn apply(c: &Connection, run_id: i64, changes: &[ItemChange]) -> AppResult<Vec<Item>> {
    if changes.is_empty() {
        return Ok(Vec::new());
    }
    let touched = write(c, run_id, changes)?;
    let mut st = c.prepare_cached(&format!("SELECT {} FROM agents_items WHERE run_id = ?1 AND item_id = ?2", item_cols()))?;
    let mut out = Vec::with_capacity(touched.len());
    for id in touched {
        if let Some(item) = st.query_row(params![run_id, id], item_from_row).optional()? {
            out.push(item);
        }
    }
    Ok(out)
}

/// Apply changes without reading the items back; returns the ids touched.
pub fn write<'a>(c: &Connection, run_id: i64, changes: &'a [ItemChange]) -> AppResult<Vec<&'a str>> {
    let now = now_rfc3339();
    let mut touched: Vec<&'a str> = Vec::new();
    for ch in changes {
        let id = match ch {
            ItemChange::Upsert(n) => {
                c.execute(
                    "INSERT INTO agents_items(run_id, item_id, ordinal, kind, status, text, tool_name, input_json, is_error, updated_at, parent_tool_use_id)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                     ON CONFLICT(run_id, item_id) DO UPDATE SET kind = excluded.kind,
                       status = CASE WHEN agents_items.result_bytes IS NULL THEN excluded.status ELSE agents_items.status END,
                       text = excluded.text, tool_name = excluded.tool_name, input_json = excluded.input_json,
                       is_error = CASE WHEN agents_items.result_bytes IS NULL THEN excluded.is_error ELSE agents_items.is_error END,
                       updated_at = excluded.updated_at, parent_tool_use_id = excluded.parent_tool_use_id",
                    params![run_id, n.item_id, n.ordinal, n.kind.as_str(), n.status, n.text, n.tool_name, n.input_json, n.is_error, now, n.parent_tool_use_id],
                )?;
                n.item_id.as_str()
            }
            ItemChange::ToolResult { item_id, result, result_bytes, is_error } => {
                let status = if *is_error { "error" } else { "done" };
                let changed = c.execute(
                    "UPDATE agents_items SET result = ?3, result_bytes = ?4, is_error = ?5, status = ?6, updated_at = ?7
                     WHERE run_id = ?1 AND item_id = ?2",
                    params![run_id, item_id, result, result_bytes, is_error, status, now],
                )?;
                if changed == 0 {
                    continue;
                }
                item_id.as_str()
            }
        };
        if !touched.contains(&id) {
            touched.push(id);
        }
    }
    Ok(touched)
}

/// Store one (capped) stream line and the item changes it makes, together.
pub fn record_line(
    c: &mut Connection,
    run_id: i64,
    seq: i64,
    kind: &str,
    subtype: Option<&str>,
    json: &str,
    changes: &[ItemChange],
) -> AppResult<Vec<Item>> {
    let tx = c.transaction()?;
    super::store::insert_event(&tx, run_id, seq, kind, subtype, json)?;
    let items = apply(&tx, run_id, changes)?;
    tx.commit()?;
    Ok(items)
}

/// The newest `limit` items before `before_ordinal` (all when None), oldest first.
pub fn page(c: &Connection, run_id: i64, before_ordinal: Option<i64>, limit: u32) -> AppResult<ItemsPage> {
    let limit = limit.clamp(1, 1000) as usize;
    let mut st = c.prepare(&format!(
        "SELECT {} FROM agents_items WHERE run_id = ?1 AND (?2 IS NULL OR ordinal < ?2) ORDER BY ordinal DESC LIMIT ?3",
        item_cols()
    ))?;
    let mut items = st.query_map(params![run_id, before_ordinal, (limit + 1) as i64], item_from_row)?.collect::<Result<Vec<_>, _>>()?;
    let has_more = items.len() > limit;
    items.truncate(limit);
    items.reverse();
    Ok(ItemsPage { items, has_more })
}

/// The stored (capped) result of one tool item; empty while it has none.
pub fn result(c: &Connection, run_id: i64, item_id: &str) -> AppResult<String> {
    let body: Option<Option<String>> = c
        .query_row("SELECT result FROM agents_items WHERE run_id = ?1 AND item_id = ?2", params![run_id, item_id], |r| r.get(0))
        .optional()?;
    body.map(Option::unwrap_or_default).ok_or_else(|| AppError::not_found("transcript item"))
}

#[cfg(test)]
#[path = "items_store_tests.rs"]
mod tests;
