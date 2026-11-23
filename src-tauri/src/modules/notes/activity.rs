//! Pages created and edited in a time range, for other modules (Home's
//! Weekly Review). Trashed pages never count.

use rusqlite::{params, Connection};

use crate::core::error::AppResult;

/// A page as a summary lists it. `title` may be blank.
#[derive(Debug, Clone, PartialEq)]
pub struct PageTitle {
    pub id: String,
    pub title: String,
    pub icon: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RangeActivity {
    pub created: i64,
    /// Edited in the range but created earlier.
    pub edited: i64,
    /// Newest first, at most the `shown` asked for.
    pub created_pages: Vec<PageTitle>,
    pub edited_pages: Vec<PageTitle>,
}

const CREATED_WHERE: &str = "deleted_at IS NULL AND created_at >= ?1 AND created_at < ?2";
const EDITED_WHERE: &str =
    "deleted_at IS NULL AND updated_at >= ?1 AND updated_at < ?2 AND NOT (created_at >= ?1 AND created_at < ?2)";

fn page_count(c: &Connection, filter: &str, from: &str, to: &str) -> AppResult<i64> {
    let sql = format!("SELECT COUNT(*) FROM notes_pages WHERE {filter}");
    Ok(c.query_row(&sql, params![from, to], |r| r.get(0))?)
}

/// `filter` and `order` are the constants above, never user input.
fn pages(c: &Connection, filter: &str, order: &str, from: &str, to: &str, shown: i64) -> AppResult<Vec<PageTitle>> {
    let sql = format!("SELECT id, title, icon FROM notes_pages WHERE {filter} ORDER BY {order} DESC LIMIT ?3");
    let mut st = c.prepare_cached(&sql)?;
    let rows = st
        .query_map(params![from, to, shown], |r| Ok(PageTitle { id: r.get(0)?, title: r.get(1)?, icon: r.get(2)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Pages created and edited in `[from, to)` (UTC instants).
pub fn between(c: &Connection, from: &str, to: &str, shown: i64) -> AppResult<RangeActivity> {
    Ok(RangeActivity {
        created: page_count(c, CREATED_WHERE, from, to)?,
        edited: page_count(c, EDITED_WHERE, from, to)?,
        created_pages: pages(c, CREATED_WHERE, "created_at", from, to, shown)?,
        edited_pages: pages(c, EDITED_WHERE, "updated_at", from, to, shown)?,
    })
}
