//! ⌘K search over courses, assessments and SAT error notes.

use rusqlite::{params, Connection};

use crate::core::error::AppResult;
use crate::core::search::{body_snippet, gather, rank_sql, short, Pattern, SearchItem};

const GROUP: &str = "study";

fn courses(c: &Connection, p: &Pattern, cap: i64) -> AppResult<Vec<SearchItem>> {
    let sql = format!(
        "SELECT id, name, archived, {} AS rk FROM study_courses
         WHERE name LIKE ?3 ESCAPE '\\' ORDER BY rk, archived, ord LIMIT ?4",
        rank_sql("name")
    );
    let mut st = c.prepare_cached(&sql)?;
    let rows = st.query_map(params![p.exact, p.prefix, p.contains, cap], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, bool>(2)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, name, archived) = row?;
        let mut it = SearchItem::new(GROUP, "course", id.to_string(), short(&name), &p.exact);
        it.subtitle = if archived { "Course · archived".into() } else { "Course".into() };
        it.route = "/study/courses".into();
        out.push(it);
    }
    Ok(out)
}

fn assessments(c: &Connection, p: &Pattern, cap: i64) -> AppResult<Vec<SearchItem>> {
    let sql = format!(
        "SELECT a.id, a.standard, c.name, a.day, a.score_text, {} AS rk
         FROM study_assessments a JOIN study_courses c ON c.id = a.course_id
         WHERE a.standard LIKE ?3 ESCAPE '\\' OR c.name LIKE ?3 ESCAPE '\\'
         ORDER BY rk, a.day DESC LIMIT ?4",
        rank_sql("a.standard")
    );
    let mut st = c.prepare_cached(&sql)?;
    let rows = st.query_map(params![p.exact, p.prefix, p.contains, cap], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, standard, course, day, score) = row?;
        let mut it = SearchItem::new(GROUP, "assessment", id.to_string(), short(&standard), &p.exact);
        it.subtitle = if score.trim().is_empty() { course } else { format!("{course} · {score}") };
        it.date = Some(day);
        it.route = "/study/courses".into();
        out.push(it);
    }
    Ok(out)
}

fn sat_errors(c: &Connection, p: &Pattern, cap: i64) -> AppResult<Vec<SearchItem>> {
    let sql = format!(
        "SELECT id, domain, cause, note, day, {} AS rk FROM study_sat_errors
         WHERE note LIKE ?3 ESCAPE '\\' OR domain LIKE ?3 ESCAPE '\\'
         ORDER BY rk, day DESC LIMIT ?4",
        rank_sql("domain")
    );
    let mut st = c.prepare_cached(&sql)?;
    let rows = st.query_map(params![p.exact, p.prefix, p.contains, cap], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, domain, cause, note, day) = row?;
        let mut it = SearchItem::new(GROUP, "sat_error", id.to_string(), short(&domain), &p.exact);
        it.title = format!("SAT note · {}", it.title);
        it.subtitle = cause;
        it.snippet = body_snippet(&note, &p.exact);
        it.date = Some(day);
        it.route = "/study/sat".into();
        out.push(it);
    }
    Ok(out)
}

/// Courses, assessments and SAT notes matching `p`, at most `cap` of each.
pub fn search(c: &Connection, p: &Pattern, cap: i64) -> AppResult<Vec<SearchItem>> {
    let mut out = Vec::new();
    gather(&mut out, "study courses", courses(c, p, cap));
    gather(&mut out, "study assessments", assessments(c, p, cap));
    gather(&mut out, "SAT notes", sat_errors(c, p, cap));
    Ok(out)
}
