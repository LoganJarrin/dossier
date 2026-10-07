//! Program versions ⇄ SQLite.

use rusqlite::{params, Connection};

use super::cache::write_guard;
use crate::core::error::AppResult;
use crate::modules::workouts::model::{Exercise, LoadMode, ProgramVersion, WorkoutDay};

/// Insert or fully replace the version effective from `from`.
pub fn put_version(c: &Connection, from: &str, program: &[WorkoutDay]) -> AppResult<()> {
    let _g = write_guard();
    c.execute("DELETE FROM workouts_program_version WHERE effective_from = ?1", [from])?;
    c.execute("INSERT INTO workouts_program_version(effective_from) VALUES (?1)", [from])?;
    let vid = c.last_insert_rowid();
    for (di, d) in program.iter().enumerate() {
        c.execute(
            "INSERT INTO workouts_program_day(version_id, day_key, dow, title, tag, position)
             VALUES (?1,?2,?3,?4,?5,?6)",
            params![vid, d.id, d.dow, d.title, d.tag, di as i64],
        )?;
        let did = c.last_insert_rowid();
        for (ei, e) in d.exercises.iter().enumerate() {
            insert_exercise(c, did, ei as i64, e)?;
        }
    }
    Ok(())
}

fn insert_exercise(c: &Connection, day_id: i64, pos: i64, e: &Exercise) -> AppResult<()> {
    let variants =
        if e.variants.is_empty() { None } else { Some(serde_json::to_string(&e.variants)?) };
    c.execute(
        "INSERT INTO workouts_program_exercise
           (day_id, exercise_key, position, name, sets, rep_low, rep_high, load_mode, muscle, pattern, note, variants)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
        params![
            day_id, e.id, pos, e.name, e.sets, e.rep_low, e.rep_high, e.mode.as_str(),
            e.muscle, e.pattern, e.note, variants
        ],
    )?;
    Ok(())
}

/// All versions ascending by date, fully hydrated.
pub fn load_versions(c: &Connection) -> AppResult<Vec<ProgramVersion>> {
    let mut vs = c.prepare(
        "SELECT id, effective_from FROM workouts_program_version ORDER BY effective_from",
    )?;
    let heads: Vec<(i64, String)> =
        vs.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    let mut ds = c.prepare(
        "SELECT id, day_key, dow, title, tag FROM workouts_program_day WHERE version_id = ?1 ORDER BY position",
    )?;
    let mut es = c.prepare(
        "SELECT exercise_key, name, sets, rep_low, rep_high, load_mode, muscle, pattern, note, variants
         FROM workouts_program_exercise WHERE day_id = ?1 ORDER BY position",
    )?;
    let mut out = Vec::with_capacity(heads.len());
    for (vid, from) in heads {
        let days: Vec<(i64, String, u32, String, String)> = ds
            .query_map([vid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
            .collect::<Result<_, _>>()?;
        let mut program = Vec::with_capacity(days.len());
        for (did, id, dow, title, tag) in days {
            let exercises = es
                .query_map([did], |r| {
                    let mode: String = r.get(5)?;
                    let variants: Option<String> = r.get(9)?;
                    Ok(Exercise {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        sets: r.get(2)?,
                        rep_low: r.get(3)?,
                        rep_high: r.get(4)?,
                        mode: LoadMode::parse(&mode).unwrap_or(LoadMode::Weighted),
                        muscle: r.get(6)?,
                        pattern: r.get(7)?,
                        note: r.get(8)?,
                        variants: variants
                            .and_then(|v| serde_json::from_str(&v).ok())
                            .unwrap_or_default(),
                    })
                })?
                .collect::<Result<_, _>>()?;
            program.push(WorkoutDay { id, dow, title, tag, exercises });
        }
        out.push(ProgramVersion { from, program });
    }
    Ok(out)
}

pub fn delete_all(c: &Connection) -> AppResult<()> {
    let _g = write_guard();
    c.execute("DELETE FROM workouts_program_version", [])?;
    Ok(())
}

pub fn delete_version(c: &Connection, from: &str) -> AppResult<()> {
    let _g = write_guard();
    c.execute("DELETE FROM workouts_program_version WHERE effective_from = ?1", [from])?;
    Ok(())
}
