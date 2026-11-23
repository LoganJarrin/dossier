//! ⌘K search over threads (title, branch) and runs (prompt, result), each
//! reported as its thread.

use rusqlite::{params, Connection};

use crate::core::error::AppResult;
use crate::core::search::{body_snippet, gather, rank_sql, short, Pattern, SearchItem, RANK_BODY};

const GROUP: &str = "agents";

fn route(thread_id: &str) -> String {
    format!("/agents/{thread_id}")
}

fn threads(c: &Connection, p: &Pattern, cap: i64) -> AppResult<Vec<SearchItem>> {
    let sql = format!(
        "SELECT t.id, t.title, t.branch, r.name, t.updated_at, t.archived, {} AS rk
         FROM agents_threads t JOIN agents_repos r ON r.id = t.repo_id
         WHERE t.side_of_thread_id IS NULL AND (t.title LIKE ?3 ESCAPE '\\' OR t.branch LIKE ?3 ESCAPE '\\')
         ORDER BY rk, t.updated_at DESC LIMIT ?4",
        rank_sql("t.title")
    );
    let mut st = c.prepare_cached(&sql)?;
    let rows = st.query_map(params![p.exact, p.prefix, p.contains, cap], |r| {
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
        let (id, title, branch, repo, updated, archived) = row?;
        let mut it = SearchItem::new(GROUP, "thread", id.clone(), short(&title), &p.exact);
        it.subtitle = format!("{repo} · {branch}{}", if archived { " · archived" } else { "" });
        if it.rank == RANK_BODY {
            it.snippet = body_snippet(&branch, &p.exact);
        }
        it.date = Some(updated);
        it.route = route(&id);
        out.push(it);
    }
    Ok(out)
}

/// Runs whose prompt or final result mentions the query; reported as their thread.
fn runs(c: &Connection, p: &Pattern, cap: i64) -> AppResult<Vec<SearchItem>> {
    let mut st = c.prepare_cached(
        "SELECT t.id, t.title, t.branch, r.name, COALESCE(ru.ended_at, ru.created_at), ru.prompt,
                COALESCE(ru.result_text, '')
         FROM agents_runs ru
         JOIN agents_threads t ON t.id = ru.thread_id
         JOIN agents_repos r ON r.id = t.repo_id
         WHERE t.side_of_thread_id IS NULL AND (ru.prompt LIKE ?1 ESCAPE '\\' OR ru.result_text LIKE ?1 ESCAPE '\\')
         ORDER BY ru.id DESC LIMIT ?2",
    )?;
    let rows = st.query_map(params![p.contains, cap], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, String>(6)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, title, branch, repo, at, prompt, result) = row?;
        let mut it = SearchItem::new(GROUP, "thread", id.clone(), short(&title), &p.exact);
        it.subtitle = format!("{repo} · {branch}");
        it.snippet = match body_snippet(&prompt, &p.exact) {
            s if s.is_empty() => body_snippet(&result, &p.exact),
            s => s,
        };
        it.date = Some(at);
        it.route = route(&id);
        out.push(it);
    }
    Ok(out)
}

/// Threads and runs matching `p`, at most `cap` of each.
pub fn search(c: &Connection, p: &Pattern, cap: i64) -> AppResult<Vec<SearchItem>> {
    let mut out = Vec::new();
    gather(&mut out, "agent threads", threads(c, p, cap));
    gather(&mut out, "agent runs", runs(c, p, cap));
    Ok(out)
}
