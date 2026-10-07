//! Diet plan versions ⇄ SQLite.

use rusqlite::{params, Connection};

use super::cache::write_guard;
use crate::core::error::AppResult;
use crate::modules::workouts::model::{DietVersion, Meal};

/// Insert or fully replace the diet version effective from `d.from`.
pub fn put_diet_version(c: &Connection, d: &DietVersion) -> AppResult<()> {
    let _g = write_guard();
    c.execute("DELETE FROM workouts_diet_version WHERE effective_from = ?1", [&d.from])?;
    c.execute(
        "INSERT INTO workouts_diet_version(effective_from, label) VALUES (?1, ?2)",
        params![d.from, d.label],
    )?;
    let vid = c.last_insert_rowid();
    for (i, m) in d.meals.iter().enumerate() {
        c.execute(
            "INSERT INTO workouts_diet_meal
               (version_id, meal_key, position, name, time_hint, components, calories, protein, snack)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![
                vid, m.id, i as i64, m.name, m.time, serde_json::to_string(&m.components)?,
                m.calories, m.protein, m.snack
            ],
        )?;
    }
    Ok(())
}

pub fn load_diets(c: &Connection) -> AppResult<Vec<DietVersion>> {
    let mut vs =
        c.prepare("SELECT id, effective_from, label FROM workouts_diet_version ORDER BY effective_from")?;
    let heads: Vec<(i64, String, String)> =
        vs.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
    let mut ms = c.prepare(
        "SELECT meal_key, name, time_hint, components, calories, protein, snack
         FROM workouts_diet_meal WHERE version_id = ?1 ORDER BY position",
    )?;
    let mut out = Vec::with_capacity(heads.len());
    for (vid, from, label) in heads {
        let meals = ms
            .query_map([vid], |r| {
                let comps: String = r.get(3)?;
                Ok(Meal {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    time: r.get(2)?,
                    components: serde_json::from_str(&comps).unwrap_or_default(),
                    calories: r.get(4)?,
                    protein: r.get(5)?,
                    snack: r.get(6)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        out.push(DietVersion { from, label, meals });
    }
    Ok(out)
}

/// Delete a version; refuses to delete the last remaining one.
pub fn delete_diet_version(c: &Connection, from: &str) -> AppResult<bool> {
    let _g = write_guard();
    let n: i64 = c.query_row("SELECT COUNT(*) FROM workouts_diet_version", [], |r| r.get(0))?;
    if n <= 1 {
        return Ok(false);
    }
    Ok(c.execute("DELETE FROM workouts_diet_version WHERE effective_from = ?1", [from])? > 0)
}
