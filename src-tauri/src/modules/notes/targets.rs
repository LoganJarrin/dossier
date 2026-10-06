//! Pages tied to something else: the daily note, under "Journal".

use rusqlite::Connection;

use super::pages::{self, NewPage, Page, RestoreMode};
use crate::core::error::AppResult;
use crate::core::time::parse_day;

const JOURNAL_KIND: &str = "notes.journal";
const DAILY_KIND: &str = "notes.daily";
const ROOT_ID: &str = "root";

/// Get or create a top-level container page identified by its link kind.
fn container(conn: &Connection, kind: &str, title: &str, icon: &str) -> AppResult<String> {
    if let Some(p) = pages::by_link(conn, kind, ROOT_ID)? {
        if p.deleted_at.is_some() {
            // Only the container returns; the pages trashed with it stay in the trash.
            pages::restore(conn, &p.id, RestoreMode::Alone { fallback_parent: None })?;
        }
        return Ok(p.id);
    }
    let page = pages::create(
        conn,
        NewPage {
            parent_id: None,
            title: title.into(),
            icon: Some(icon.into()),
            linked_kind: Some(kind.into()),
            linked_id: Some(ROOT_ID.into()),
        },
    )?;
    Ok(page.meta.id)
}

/// Open or create the `YYYY-MM-DD` page under Journal.
pub fn daily(conn: &Connection, day: &str) -> AppResult<Page> {
    parse_day(day)?;
    if let Some(p) = pages::by_link(conn, DAILY_KIND, day)? {
        if p.deleted_at.is_some() {
            let journal = container(conn, JOURNAL_KIND, "Journal", "📓")?;
            pages::restore(conn, &p.id, RestoreMode::Alone { fallback_parent: Some(&journal) })?;
            return pages::get(conn, &p.id);
        }
        return pages::get(conn, &p.id);
    }
    let journal = container(conn, JOURNAL_KIND, "Journal", "📓")?;
    pages::create(
        conn,
        NewPage {
            parent_id: Some(journal),
            title: day.into(),
            icon: Some("🗓️".into()),
            linked_kind: Some(DAILY_KIND.into()),
            linked_id: Some(day.into()),
        },
    )
}

