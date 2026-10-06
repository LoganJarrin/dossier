//! Full-text search over the plain-text projection (FTS5) and `[[Title]]`
//! backlinks.

use rusqlite::{params, Connection};
use serde::Serialize;

use crate::core::error::{AppError, AppResult};
use crate::core::search::{body_snippet, gather, short, Pattern, SearchItem, HL_START};

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub id: String,
    pub parent_id: Option<String>,
    pub title: String,
    pub icon: Option<String>,
    pub updated_at: String,
    /// Body excerpt with matches wrapped in U+0002 … U+0003. Control characters
    /// never appear in typed text, so the frontend splits on them instead of
    /// rendering HTML.
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PageRef {
    pub id: String,
    pub title: String,
    pub icon: Option<String>,
    pub updated_at: String,
}

/// Turn free text into a safe FTS5 query: every token becomes a quoted
/// prefix term (`"foo"*`) and the terms are ANDed. Returns None when the
/// input has no searchable characters.
pub fn match_query(input: &str) -> Option<String> {
    let terms: Vec<String> = input
        .split(|c: char| c.is_whitespace())
        .map(|t| t.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|t| !t.is_empty())
        .take(12)
        .map(|t| format!("\"{}\"*", t.replace('"', "\"\"")))
        .collect();
    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" "))
    }
}

pub fn search(conn: &Connection, query: &str, limit: u32) -> AppResult<Vec<SearchHit>> {
    if query.len() > 500 {
        return Err(AppError::invalid("Search text can be at most 500 characters."));
    }
    let Some(q) = match_query(query) else {
        return Ok(Vec::new());
    };
    let limit = limit.clamp(1, 100);
    let mut st = conn.prepare(
        "SELECT p.id, p.parent_id, p.title, p.icon, p.updated_at,
                snippet(notes_pages_fts, 2, char(2), char(3), '…', 14)
         FROM notes_pages_fts
         JOIN notes_pages p ON p.id = notes_pages_fts.page_id
         WHERE notes_pages_fts MATCH ?1 AND p.deleted_at IS NULL
         ORDER BY bm25(notes_pages_fts, 0.0, 5.0, 1.0)
         LIMIT ?2",
    )?;
    let rows = st.query_map(params![q, limit], |r| {
        Ok(SearchHit {
            id: r.get(0)?,
            parent_id: r.get(1)?,
            title: r.get(2)?,
            icon: r.get(3)?,
            updated_at: r.get(4)?,
            snippet: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// Live pages whose text mentions `[[<title of id>]]`.
pub fn backlinks(conn: &Connection, id: &str) -> AppResult<Vec<PageRef>> {
    let title: Option<String> = conn
        .query_row("SELECT title FROM notes_pages WHERE id = ?1", [id], |r| r.get(0))
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(other),
        })?;
    let Some(title) = title.filter(|t| !t.trim().is_empty()) else {
        return Ok(Vec::new());
    };
    let needle = format!("[[{title}]]");
    let mut st = conn.prepare(
        "SELECT id, title, icon, updated_at FROM notes_pages
         WHERE deleted_at IS NULL AND id <> ?1 AND instr(plain_text, ?2) > 0
         ORDER BY updated_at DESC LIMIT 50",
    )?;
    let rows = st.query_map(params![id, needle], |r| {
        Ok(PageRef { id: r.get(0)?, title: r.get(1)?, icon: r.get(2)?, updated_at: r.get(3)? })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

// ---- ⌘K search ----

fn page_items(c: &Connection, p: &Pattern, cap: i64) -> AppResult<Vec<SearchItem>> {
    Ok(search(c, &p.exact, cap as u32)?
        .into_iter()
        .map(|h| {
            let title = if h.title.trim().is_empty() { "Untitled".to_string() } else { short(&h.title) };
            let mut it = SearchItem::new("notes", "note", h.id.clone(), title, &p.exact);
            it.subtitle = "Note".into();
            it.snippet = if h.snippet.contains(HL_START) { h.snippet } else { String::new() };
            it.date = Some(h.updated_at);
            it.route = format!("/notes/{}", h.id);
            it
        })
        .collect())
}

fn comment_route(kind: &str, id: &str) -> (String, &'static str) {
    match kind {
        "agents.run" => (format!("/review?run={id}"), "Comment on an agent run"),
        "notes.page" => (format!("/notes/{id}"), "Comment on a note"),
        _ => ("/notes/comments".into(), "Comment"),
    }
}

fn comment_items(c: &Connection, p: &Pattern, cap: i64) -> AppResult<Vec<SearchItem>> {
    let mut st = c.prepare_cached(
        "SELECT id, target_kind, target_id, body, updated_at, resolved FROM notes_comments
         WHERE body LIKE ?1 ESCAPE '\\' ORDER BY updated_at DESC LIMIT ?2",
    )?;
    let rows = st.query_map(params![p.contains, cap], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, bool>(5)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, kind, target, body, updated, resolved) = row?;
        let first = body.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
        let mut it = SearchItem::new("comments", "comment", id, short(first), &p.exact);
        let (route, label) = comment_route(&kind, &target);
        it.subtitle = if resolved { format!("{label} · resolved") } else { label.into() };
        it.snippet = body_snippet(&body, &p.exact);
        it.date = Some(updated);
        it.route = route;
        out.push(it);
    }
    Ok(out)
}

/// Pages (full text) and comments matching `p` as ⌘K results, at most `cap` of each.
pub fn items(c: &Connection, p: &Pattern, cap: i64) -> AppResult<Vec<SearchItem>> {
    let mut out = Vec::new();
    gather(&mut out, "notes", page_items(c, p, cap));
    gather(&mut out, "comments", comment_items(c, p, cap));
    Ok(out)
}
