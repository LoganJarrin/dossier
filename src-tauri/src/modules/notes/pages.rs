//! Page CRUD, tree moves and trash. Plain functions over a `Connection` so
//! they are unit-testable against `Db::open_in_memory()`.

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use super::{doc, validate};
use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;

const META_COLS: &str = "id, parent_id, title, icon, position, favorite, linked_kind, linked_id, \
                         created_at, updated_at, deleted_at";

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PageMeta {
    pub id: String,
    pub parent_id: Option<String>,
    pub title: String,
    pub icon: Option<String>,
    pub position: f64,
    pub favorite: bool,
    pub linked_kind: Option<String>,
    pub linked_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    #[serde(flatten)]
    pub meta: PageMeta,
    /// BlockNote document as a JSON string; the frontend parses it.
    pub content_json: String,
}

/// Partial update. `icon: Some("")` clears the icon.
#[derive(Debug, Default, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PagePatch {
    pub title: Option<String>,
    pub icon: Option<String>,
    pub content_json: Option<String>,
    pub favorite: Option<bool>,
    /// The page's `updatedAt` the content was edited from. When the page has
    /// changed since (blocks appended by another module, another window), a
    /// content save is refused with a conflict instead of overwriting it.
    pub base_updated_at: Option<String>,
}

/// What `restore` brings back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreMode<'a> {
    /// The page and everything trashed in the same action under it.
    WithBatch,
    /// Just the page. If its parent is gone or in the trash, it comes back
    /// under `fallback_parent` (None: at the root).
    Alone { fallback_parent: Option<&'a str> },
}

/// Someone else changed the page after the editor loaded it.
pub const STALE_EDIT: &str = "This page changed since you opened it. Reload it to see the latest version.";

#[derive(Debug, Default, Clone)]
pub struct NewPage {
    pub parent_id: Option<String>,
    pub title: String,
    pub icon: Option<String>,
    pub linked_kind: Option<String>,
    pub linked_id: Option<String>,
}

fn meta_from_row(r: &Row) -> rusqlite::Result<PageMeta> {
    Ok(PageMeta {
        id: r.get(0)?,
        parent_id: r.get(1)?,
        title: r.get(2)?,
        icon: r.get(3)?,
        position: r.get(4)?,
        favorite: r.get::<_, i64>(5)? != 0,
        linked_kind: r.get(6)?,
        linked_id: r.get(7)?,
        created_at: r.get(8)?,
        updated_at: r.get(9)?,
        deleted_at: r.get(10)?,
    })
}

fn query_metas(conn: &Connection, where_sql: &str, args: &[&dyn rusqlite::ToSql]) -> AppResult<Vec<PageMeta>> {
    let sql = format!("SELECT {META_COLS} FROM notes_pages p WHERE {where_sql}");
    let mut st = conn.prepare(&sql)?;
    let rows = st.query_map(args, meta_from_row)?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// Every live page (no content), ordered for building the tree.
pub fn list_tree(conn: &Connection) -> AppResult<Vec<PageMeta>> {
    query_metas(conn, "deleted_at IS NULL ORDER BY position, created_at", &[])
}

/// Trash roots: deleted pages whose parent was not deleted in the same action.
pub fn list_trash(conn: &Connection) -> AppResult<Vec<PageMeta>> {
    query_metas(
        conn,
        "deleted_at IS NOT NULL AND NOT EXISTS (
            SELECT 1 FROM notes_pages q WHERE q.id = p.parent_id AND q.trash_batch = p.trash_batch)
         ORDER BY deleted_at DESC",
        &[],
    )
}

pub fn get(conn: &Connection, id: &str) -> AppResult<Page> {
    let sql = format!("SELECT {META_COLS}, content_json FROM notes_pages WHERE id = ?1");
    conn.query_row(&sql, [id], |r| Ok(Page { meta: meta_from_row(r)?, content_json: r.get(11)? }))
        .optional()?
        .ok_or_else(|| AppError::not_found("That page"))
}

/// [`get`] without the content, which can run to megabytes.
fn get_meta(conn: &Connection, id: &str) -> AppResult<PageMeta> {
    query_metas(conn, "id = ?1", &[&id])?.pop().ok_or_else(|| AppError::not_found("That page"))
}

fn is_live(conn: &Connection, id: &str) -> AppResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM notes_pages WHERE id = ?1 AND deleted_at IS NULL)",
        [id],
        |r| r.get(0),
    )?)
}

fn require_live(conn: &Connection, id: &str) -> AppResult<()> {
    if is_live(conn, id)? {
        Ok(())
    } else {
        Err(AppError::not_found("That page"))
    }
}

fn next_position(conn: &Connection, parent_id: Option<&str>) -> AppResult<f64> {
    Ok(conn.query_row(
        "SELECT COALESCE(MAX(position), 0) + 1 FROM notes_pages WHERE parent_id IS ?1",
        [parent_id],
        |r| r.get(0),
    )?)
}

pub fn create(conn: &Connection, new: NewPage) -> AppResult<Page> {
    validate::title(&new.title)?;
    if let Some(i) = &new.icon {
        validate::icon(i)?;
    }
    if let Some(p) = &new.parent_id {
        require_live(conn, p)?;
    }
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_rfc3339();
    let pos = next_position(conn, new.parent_id.as_deref())?;
    conn.execute(
        "INSERT INTO notes_pages
           (id, parent_id, title, icon, position, linked_kind, linked_id, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
        params![id, new.parent_id, new.title, new.icon.filter(|i| !i.is_empty()), pos, new.linked_kind, new.linked_id, now],
    )?;
    get(conn, &id)
}

pub fn update(conn: &Connection, id: &str, patch: PagePatch) -> AppResult<PageMeta> {
    apply(conn, id, check(patch)?)
}

/// A patch that passed validation, with the plain text derived from its
/// content. Built by `check` before taking the database lock: parsing a
/// page of up to 5 MB twice is the slow part of a save.
pub struct Checked {
    patch: PagePatch,
    plain_text: Option<String>,
}

pub fn check(patch: PagePatch) -> AppResult<Checked> {
    if let Some(t) = &patch.title {
        validate::title(t)?;
    }
    if let Some(i) = &patch.icon {
        validate::icon(i)?;
    }
    let plain_text = match &patch.content_json {
        Some(c) => {
            validate::content_json(c)?;
            let p = doc::plain_text(c)?;
            validate::plain_text(&p)?;
            Some(p)
        }
        None => None,
    };
    Ok(Checked { patch, plain_text })
}

pub fn apply(conn: &Connection, id: &str, checked: Checked) -> AppResult<PageMeta> {
    let Checked { patch, plain_text } = checked;
    let current = get_meta(conn, id)?;
    if current.deleted_at.is_some() {
        return Err(AppError::not_found("That page"));
    }
    if patch.content_json.is_some() && patch.base_updated_at.as_deref().is_some_and(|b| b != current.updated_at) {
        return Err(AppError::Conflict(STALE_EDIT.into()));
    }
    // Toggling favorite alone does not count as an edit.
    let edits = patch.title.is_some() || patch.icon.is_some() || patch.content_json.is_some();
    conn.execute(
        "UPDATE notes_pages SET
           title        = COALESCE(?2, title),
           icon         = CASE WHEN ?3 IS NULL THEN icon WHEN ?3 = '' THEN NULL ELSE ?3 END,
           content_json = COALESCE(?4, content_json),
           plain_text   = COALESCE(?5, plain_text),
           favorite     = COALESCE(?6, favorite),
           updated_at   = CASE WHEN ?7 THEN ?8 ELSE updated_at END
         WHERE id = ?1",
        params![
            id,
            patch.title,
            patch.icon,
            patch.content_json,
            plain_text,
            patch.favorite.map(i64::from),
            edits,
            now_rfc3339()
        ],
    )?;
    get_meta(conn, id)
}

/// Ids from `id` up to the root, starting with `id` itself.
pub fn ancestors(conn: &Connection, id: &str) -> AppResult<Vec<String>> {
    let mut st = conn.prepare(
        "WITH RECURSIVE up(id, parent_id, depth) AS (
            SELECT id, parent_id, 0 FROM notes_pages WHERE id = ?1
            UNION ALL
            SELECT p.id, p.parent_id, up.depth + 1 FROM notes_pages p
              JOIN up ON p.id = up.parent_id WHERE up.depth < 1000)
         SELECT id FROM up ORDER BY depth",
    )?;
    let rows = st.query_map([id], |r| r.get(0))?;
    Ok(rows.collect::<Result<Vec<String>, _>>()?)
}

/// Re-parent and/or reorder. `position: None` appends at the end.
pub fn move_page(
    conn: &Connection,
    id: &str,
    parent_id: Option<&str>,
    position: Option<f64>,
) -> AppResult<PageMeta> {
    require_live(conn, id)?;
    if let Some(p) = parent_id {
        require_live(conn, p)?;
        if ancestors(conn, p)?.iter().any(|a| a == id) {
            return Err(AppError::invalid("A page cannot be moved inside itself."));
        }
    }
    let pos = match position {
        Some(p) => {
            validate::position(p)?;
            p
        }
        None => next_position(conn, parent_id)?,
    };
    conn.execute(
        "UPDATE notes_pages SET parent_id = ?2, position = ?3 WHERE id = ?1",
        params![id, parent_id, pos],
    )?;
    Ok(get(conn, id)?.meta)
}

const SUBTREE: &str = "WITH RECURSIVE down(id) AS (
    SELECT ?1 UNION SELECT p.id FROM notes_pages p JOIN down ON p.parent_id = down.id)";

/// Move a page and its live descendants to the trash as one batch, so they
/// can come back together.
pub fn trash(conn: &Connection, id: &str) -> AppResult<()> {
    require_live(conn, id)?;
    conn.execute(
        &format!(
            "{SUBTREE} UPDATE notes_pages SET deleted_at = ?2, trash_batch = ?3
             WHERE id IN (SELECT id FROM down) AND deleted_at IS NULL"
        ),
        params![id, now_rfc3339(), uuid::Uuid::new_v4().to_string()],
    )?;
    Ok(())
}

/// Put a restored page back under a live parent: its own, else `fallback`.
fn reattach(conn: &Connection, id: &str, parent_id: Option<&str>, fallback: Option<&str>) -> AppResult<()> {
    let parent_live = match parent_id {
        Some(p) => is_live(conn, p)?,
        None => true,
    };
    if !parent_live {
        let pos = next_position(conn, fallback)?;
        conn.execute("UPDATE notes_pages SET parent_id = ?2, position = ?3 WHERE id = ?1", params![id, fallback, pos])?;
    }
    Ok(())
}

/// Bring a trashed page back (see [`RestoreMode`]). A live page is returned as is.
pub fn restore(conn: &Connection, id: &str, mode: RestoreMode) -> AppResult<PageMeta> {
    let page = get(conn, id)?.meta;
    if page.deleted_at.is_none() {
        return Ok(page);
    }
    let fallback = match mode {
        RestoreMode::WithBatch => {
            conn.execute(
                &format!(
                    "{SUBTREE} UPDATE notes_pages SET deleted_at = NULL, trash_batch = NULL
                     WHERE id IN (SELECT id FROM down)
                       AND trash_batch = (SELECT trash_batch FROM notes_pages WHERE id = ?1)"
                ),
                [id],
            )?;
            None
        }
        RestoreMode::Alone { fallback_parent } => {
            conn.execute("UPDATE notes_pages SET deleted_at = NULL, trash_batch = NULL WHERE id = ?1", [id])?;
            fallback_parent
        }
    };
    reattach(conn, id, page.parent_id.as_deref(), fallback)?;
    Ok(get(conn, id)?.meta)
}

/// Permanently delete a trashed page (children cascade).
pub fn purge(conn: &Connection, id: &str) -> AppResult<()> {
    let page = get(conn, id)?.meta;
    if page.deleted_at.is_none() {
        return Err(AppError::invalid("Move the page to the trash before deleting it forever."));
    }
    conn.execute("DELETE FROM notes_pages WHERE id = ?1", [id])?;
    Ok(())
}

pub fn empty_trash(conn: &Connection) -> AppResult<usize> {
    Ok(conn.execute("DELETE FROM notes_pages WHERE deleted_at IS NOT NULL", [])?)
}

/// Find a page by its link, including trashed ones.
pub fn by_link(conn: &Connection, kind: &str, link_id: &str) -> AppResult<Option<PageMeta>> {
    Ok(query_metas(conn, "linked_kind = ?1 AND linked_id = ?2", &[&kind, &link_id])?
        .into_iter()
        .next())
}
