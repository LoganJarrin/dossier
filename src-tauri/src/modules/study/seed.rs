//! Idempotent, versioned seed (port of `convex/seed.ts`).
//!
//! On a fresh database it inserts everything. When `SEED_VERSION` moves it
//! re-syncs plan text (topic names, milestone labels, course kinds, checklist
//! labels) by stable key without touching counts, statuses or user rows. Editable
//! lists (timeline, resources) are seeded only once, so a deleted row stays deleted.

use rusqlite::{params, Connection, OptionalExtension, Transaction};

use super::vocab::{course_kind_of, SatSection};
use crate::core::error::AppResult;
use crate::core::personal::{self, Study};

pub const SEED_VERSION: &str = "2026-10-06";
const SEED_KEY: &str = "seed_version";

pub fn run(conn: &mut Connection) -> AppResult<bool> {
    let marker: Option<String> =
        conn.query_row("SELECT value FROM study_meta WHERE key = ?1", [SEED_KEY], |r| r.get(0)).optional()?;
    if marker.as_deref() == Some(SEED_VERSION) {
        return Ok(false);
    }
    let tx = conn.transaction()?;
    sync(&tx, marker.is_none())?;
    tx.execute(
        "INSERT INTO study_meta(key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![SEED_KEY, SEED_VERSION],
    )?;
    tx.commit()?;
    Ok(true)
}

/// Bring definitional rows up to date from the personal config's `[study]`.
/// `fresh` also seeds courses and the editable lists. Imports call this after
/// replacing data.
pub fn sync(tx: &Transaction, fresh: bool) -> AppResult<()> {
    let s = &personal::get().study;
    for (ord, m) in s.milestones.iter().enumerate() {
        tx.execute(
            "INSERT INTO study_milestones(slug, label, target, ord) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(slug) DO UPDATE SET label = excluded.label, target = excluded.target, ord = excluded.ord",
            params![m.key, m.label, m.target, ord as i64],
        )?;
    }
    for (ord, c) in s.app_checks.iter().enumerate() {
        tx.execute(
            "INSERT INTO study_app_checks(key, label, detail, ord) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(key) DO UPDATE SET label = excluded.label, detail = excluded.detail, ord = excluded.ord",
            params![c.key, c.label, c.detail, ord as i64],
        )?;
    }
    for section in SatSection::ALL {
        tx.execute("INSERT OR IGNORE INTO study_sat_counts(section, count) VALUES (?1, 0)", [section])?;
    }
    sync_courses(tx, fresh, s)?;
    seed_if_empty(tx, "study_albert_sets", |tx| {
        for (ord, unit) in s.albert_units.iter().enumerate() {
            tx.execute("INSERT INTO study_albert_sets(unit, ord) VALUES (?1, ?2)", params![unit, ord as i64])?;
        }
        Ok(())
    })?;
    if fresh {
        seed_if_empty(tx, "study_timeline_items", |tx| seed_timeline(tx, s))?;
        seed_if_empty(tx, "study_resource_links", |tx| seed_resources(tx, s))?;
    }
    Ok(())
}

/// Fresh: insert the configured courses. Otherwise only fill in a missing kind.
fn sync_courses(tx: &Transaction, fresh: bool, s: &Study) -> AppResult<()> {
    let empty: bool = tx.query_row("SELECT NOT EXISTS(SELECT 1 FROM study_courses)", [], |r| r.get(0))?;
    if fresh && empty {
        for (ord, course) in s.courses.iter().enumerate() {
            tx.execute(
                "INSERT INTO study_courses(name, kind, ord) VALUES (?1, ?2, ?3)",
                params![course.name, course.kind, ord as i64],
            )?;
        }
        return Ok(());
    }
    let unkinded: Vec<(i64, String)> = {
        let mut st = tx.prepare("SELECT id, name FROM study_courses WHERE kind IS NULL")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    for (id, name) in unkinded {
        if let Some(kind) = course_kind_of(&name) {
            let taken: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM study_courses WHERE kind = ?1 AND archived = 0)",
                [kind],
                |r| r.get(0),
            )?;
            if !taken {
                tx.execute("UPDATE study_courses SET kind = ?1 WHERE id = ?2", params![kind, id])?;
            }
        }
    }
    Ok(())
}

fn seed_if_empty(
    tx: &Transaction,
    table: &'static str,
    insert: impl FnOnce(&Transaction) -> AppResult<()>,
) -> AppResult<()> {
    // `table` is always one of our own literals, never user input.
    let empty: bool = tx.query_row(&format!("SELECT NOT EXISTS(SELECT 1 FROM {table})"), [], |r| r.get(0))?;
    if empty {
        insert(tx)?;
    }
    Ok(())
}

fn seed_timeline(tx: &Transaction, s: &Study) -> AppResult<()> {
    for (ord, t) in s.timeline.iter().enumerate() {
        tx.execute(
            "INSERT INTO study_timeline_items(list, when_label, what, day, ord) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![t.list, t.when, t.what, t.day.as_deref().unwrap_or(""), ord as i64],
        )?;
    }
    Ok(())
}

fn seed_resources(tx: &Transaction, s: &Study) -> AppResult<()> {
    for (ord, r) in s.resources.iter().enumerate() {
        tx.execute(
            "INSERT INTO study_resource_links(grp, section, label, url, note, ord) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![r.group, r.section, r.label, expand_url(&r.url), r.note, ord as i64],
        )?;
    }
    Ok(())
}

/// `pl:<id>` is a YouTube playlist, `v:<id>` a video; anything else is a full URL.
pub fn expand_url(compact: &str) -> String {
    if let Some(id) = compact.strip_prefix("pl:") {
        format!("https://www.youtube.com/playlist?list={id}")
    } else if let Some(id) = compact.strip_prefix("v:") {
        format!("https://www.youtube.com/watch?v={id}")
    } else {
        compact.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_conn;
    use super::*;

    fn count(c: &Connection, table: &str) -> i64 {
        c.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0)).unwrap()
    }

    fn study() -> &'static Study {
        &personal::get().study
    }

    #[test]
    fn fresh_seed_inserts_everything_once() {
        let mut c = test_conn();
        let s = study();
        assert_eq!(count(&c, "study_milestones"), s.milestones.len() as i64);
        assert_eq!(count(&c, "study_courses"), s.courses.len() as i64);
        assert_eq!(count(&c, "study_albert_sets"), s.albert_units.len() as i64);
        assert_eq!(count(&c, "study_app_checks"), s.app_checks.len() as i64);
        assert_eq!(count(&c, "study_timeline_items"), s.timeline.len() as i64);
        assert_eq!(count(&c, "study_resource_links"), s.resources.len() as i64);
        assert!(!run(&mut c).unwrap(), "same version is a no-op");
    }

    #[test]
    fn version_bump_keeps_user_state_and_deletions() {
        let mut c = test_conn();
        let s = study();
        let (m, last) = (&s.milestones[0], &s.courses[s.courses.len() - 1]);
        c.execute("UPDATE study_milestones SET status = 2, label = 'x' WHERE slug = ?1", [&m.key]).unwrap();
        c.execute("DELETE FROM study_courses WHERE kind = ?1", [&last.kind]).unwrap();
        c.execute("DELETE FROM study_timeline_items WHERE list = 'sat'", []).unwrap();
        c.execute("UPDATE study_meta SET value = 'old' WHERE key = 'seed_version'", []).unwrap();
        assert!(run(&mut c).unwrap());
        let (status, label): (i64, String) = c
            .query_row("SELECT status, label FROM study_milestones WHERE slug = ?1", [&m.key], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!((status, label.as_str()), (2, m.label.as_str()));
        assert_eq!(count(&c, "study_courses"), s.courses.len() as i64 - 1);
        let sat_items = s.timeline.iter().filter(|t| t.list == "sat").count();
        assert!(sat_items > 0);
        assert_eq!(count(&c, "study_timeline_items"), (s.timeline.len() - sat_items) as i64);
    }

    #[test]
    fn urls_expand() {
        assert_eq!(expand_url("pl:ABC"), "https://www.youtube.com/playlist?list=ABC");
        assert_eq!(expand_url("v:xyz"), "https://www.youtube.com/watch?v=xyz");
        assert_eq!(expand_url("https://a.b"), "https://a.b");
        assert!(study().resources.iter().all(|r| expand_url(&r.url).starts_with("https://")));
    }

    #[test]
    fn existing_courses_gain_a_kind_by_name() {
        let mut c = test_conn();
        c.execute("UPDATE study_courses SET kind = NULL, name = 'Physics (Mr B)' WHERE kind = 'physics'", []).unwrap();
        c.execute("UPDATE study_meta SET value = 'old'", []).unwrap();
        run(&mut c).unwrap();
        let kind: Option<String> =
            c.query_row("SELECT kind FROM study_courses WHERE name = 'Physics (Mr B)'", [], |r| r.get(0)).unwrap();
        assert_eq!(kind.as_deref(), Some("physics"));
    }
}
