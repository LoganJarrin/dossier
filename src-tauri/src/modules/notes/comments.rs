//! Threaded comments on any target in the app (an agent run, a page, a repo).
//! Replies are one level deep: replying to a reply attaches to its root.

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use super::validate;
use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;

const COLS: &str = "id, target_kind, target_id, anchor_json, body, resolved, parent_id, created_at, updated_at";

/// Where in the target a comment points: a file and line of a diff, or a
/// quoted span of agent output.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Anchor {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: String,
    pub target_kind: String,
    pub target_id: String,
    pub anchor: Option<Anchor>,
    pub body: String,
    pub resolved: bool,
    pub parent_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

fn from_row(r: &Row) -> rusqlite::Result<Comment> {
    let anchor: Option<String> = r.get(3)?;
    Ok(Comment {
        id: r.get(0)?,
        target_kind: r.get(1)?,
        target_id: r.get(2)?,
        // A malformed anchor is dropped rather than failing the whole list.
        anchor: anchor.and_then(|a| serde_json::from_str(&a).ok()),
        body: r.get(4)?,
        resolved: r.get::<_, i64>(5)? != 0,
        parent_id: r.get(6)?,
        created_at: r.get(7)?,
        updated_at: r.get(8)?,
    })
}

/// Trim the anchor, reject oversize parts, and collapse an empty one to None.
fn clean_anchor(a: Option<Anchor>) -> AppResult<Option<Anchor>> {
    let Some(a) = a else { return Ok(None) };
    let file = a.file.map(|f| f.trim().to_string()).filter(|f| !f.is_empty());
    let quote = a.quote.map(|q| q.trim().to_string()).filter(|q| !q.is_empty());
    if file.as_ref().is_some_and(|f| f.chars().count() > validate::MAX_FILE_CHARS) {
        return Err(AppError::invalid("The anchored file path is too long."));
    }
    let quote = quote.map(|q| {
        if q.chars().count() > validate::MAX_QUOTE_CHARS {
            q.chars().take(validate::MAX_QUOTE_CHARS).collect::<String>() + "…"
        } else {
            q
        }
    });
    let cleaned = Anchor { file, line: a.line, quote };
    Ok((cleaned != Anchor::default()).then_some(cleaned))
}

pub fn get(conn: &Connection, id: &str) -> AppResult<Comment> {
    conn.query_row(&format!("SELECT {COLS} FROM notes_comments WHERE id = ?1"), [id], from_row)
        .optional()?
        .ok_or_else(|| AppError::not_found("That comment"))
}

/// Every comment on a target, oldest first (roots and replies together).
pub fn list(conn: &Connection, kind: &str, target_id: &str) -> AppResult<Vec<Comment>> {
    validate::target_kind(kind)?;
    validate::target_id(target_id)?;
    let mut st = conn.prepare(&format!(
        "SELECT {COLS} FROM notes_comments WHERE target_kind = ?1 AND target_id = ?2
         ORDER BY created_at, rowid"
    ))?;
    let rows = st.query_map(params![kind, target_id], from_row)?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

pub struct NewComment {
    pub target_kind: String,
    pub target_id: String,
    pub anchor: Option<Anchor>,
    pub body: String,
    pub parent_id: Option<String>,
}

pub fn add(conn: &Connection, new: NewComment) -> AppResult<Comment> {
    validate::target_kind(&new.target_kind)?;
    validate::target_id(&new.target_id)?;
    validate::comment_body(&new.body)?;
    let anchor = clean_anchor(new.anchor)?;
    let parent_id = match new.parent_id {
        Some(pid) => {
            let parent = get(conn, &pid)?;
            if parent.target_kind != new.target_kind || parent.target_id != new.target_id {
                return Err(AppError::invalid("A reply must be on the same target as its thread."));
            }
            Some(parent.parent_id.unwrap_or(parent.id))
        }
        None => None,
    };
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_rfc3339();
    let anchor_json = anchor.map(|a| serde_json::to_string(&a)).transpose()?;
    conn.execute(
        "INSERT INTO notes_comments
           (id, target_kind, target_id, anchor_json, body, resolved, parent_id, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?7, ?7)",
        params![id, new.target_kind, new.target_id, anchor_json, new.body.trim_end(), parent_id, now],
    )?;
    // A new reply reopens a resolved thread.
    if let Some(root) = &parent_id {
        conn.execute(
            "UPDATE notes_comments SET resolved = 0, updated_at = ?2 WHERE id = ?1 AND resolved = 1",
            params![root, now],
        )?;
    }
    get(conn, &id)
}

pub fn update(conn: &Connection, id: &str, body: Option<String>, resolved: Option<bool>) -> AppResult<Comment> {
    if let Some(b) = &body {
        validate::comment_body(b)?;
    }
    let current = get(conn, id)?;
    if resolved.is_some() && current.parent_id.is_some() {
        return Err(AppError::invalid("Resolve the thread, not a reply."));
    }
    conn.execute(
        "UPDATE notes_comments SET
           body = COALESCE(?2, body),
           resolved = COALESCE(?3, resolved),
           updated_at = ?4
         WHERE id = ?1",
        params![id, body.as_deref().map(str::trim_end), resolved.map(i64::from), now_rfc3339()],
    )?;
    get(conn, id)
}

/// Delete a comment; deleting a thread root deletes its replies.
pub fn delete(conn: &Connection, id: &str) -> AppResult<()> {
    let n = conn.execute("DELETE FROM notes_comments WHERE id = ?1", [id])?;
    if n == 0 {
        return Err(AppError::not_found("That comment"));
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct InboxItem {
    #[serde(flatten)]
    pub comment: Comment,
    pub reply_count: u32,
}

/// Unresolved thread roots across every target, newest first.
pub fn inbox(conn: &Connection, limit: u32) -> AppResult<Vec<InboxItem>> {
    let cols = COLS.split(", ").map(|c| format!("c.{c}")).collect::<Vec<_>>().join(", ");
    let mut st = conn.prepare(&format!(
        "SELECT {cols},
                (SELECT COUNT(*) FROM notes_comments r WHERE r.parent_id = c.id)
         FROM notes_comments c
         WHERE c.parent_id IS NULL AND c.resolved = 0
         ORDER BY c.created_at DESC LIMIT ?1"
    ))?;
    let rows = st.query_map([limit.clamp(1, 500)], |r| {
        Ok(InboxItem { comment: from_row(r)?, reply_count: r.get(9)? })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}
