//! ⌘K search over exercise names in the program and its swaps.

use rusqlite::{params, Connection};

use crate::core::error::AppResult;
use crate::core::search::{rank_sql, short, Pattern, SearchItem};

/// Exercises whose name matches `p`, once per name, at most `cap`.
pub fn search(c: &Connection, p: &Pattern, cap: i64) -> AppResult<Vec<SearchItem>> {
    let sql = format!(
        "SELECT name, MIN(exercise_key), MAX(COALESCE(muscle, '')), {} AS rk FROM (
           SELECT name, exercise_key, muscle FROM workouts_program_exercise
           UNION ALL SELECT name, exercise_key, NULL FROM workouts_exercise_swap
         )
         WHERE name LIKE ?3 ESCAPE '\\'
         GROUP BY lower(name) ORDER BY rk, name LIMIT ?4",
        rank_sql("name")
    );
    let mut st = c.prepare_cached(&sql)?;
    let rows = st.query_map(params![p.exact, p.prefix, p.contains, cap], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (name, key, muscle) = row?;
        let mut it = SearchItem::new("training", "exercise", key, short(&name), &p.exact);
        it.subtitle = if muscle.is_empty() { "Exercise".into() } else { format!("Exercise · {muscle}") };
        it.route = "/training/progression".into();
        out.push(it);
    }
    Ok(out)
}
