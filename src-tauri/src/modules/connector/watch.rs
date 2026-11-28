//! Which writes can change the snapshot: a one-row counter that SQL triggers
//! bump on every insert, update and delete in the tables the snapshot reads
//! (every `study_*` table, the calendar tables in integrations, and the
//! `study.*` settings). The engine polls it instead of the connection's global
//! write counter, so agent events, notes and the connector's own bookkeeping
//! no longer wake a publish.
//!
//! Triggers rather than bumps in Rust: study writes are spread over ~30 files,
//! and triggers also see bulk `DELETE FROM t` (which skips SQLite's update hook),
//! commit and roll back with the write itself, and filter `settings` by key.
//! They are (re)installed at every launch from `sqlite_master`, so a new study
//! table, or one a migration rebuilt (which drops its triggers), is covered.

use rusqlite::Connection;

use crate::core::db::Migration;
use crate::core::error::AppResult;

pub const MIGRATIONS: &[Migration] = &[Migration {
    name: "connector_001_data_version",
    sql: "CREATE TABLE connector_data_version (id INTEGER PRIMARY KEY CHECK (id = 1), v INTEGER NOT NULL);
          INSERT INTO connector_data_version(id, v) VALUES (1, 0);",
}];

/// Calendar tables `integrations::calendars` reads for the snapshot.
const CALENDAR_TABLES: [&str; 4] =
    ["integrations_events", "integrations_calendars", "integrations_ics_calendars", "integrations_google_accounts"];

const BUMP: &str = "UPDATE connector_data_version SET v = v + 1 WHERE id = 1;";

fn watched_tables(c: &Connection) -> AppResult<Vec<String>> {
    let mut st = c.prepare(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND sql NOT LIKE 'CREATE VIRTUAL%'
           AND (name LIKE 'study\\_%' ESCAPE '\\' OR name IN (?1, ?2, ?3, ?4))
         ORDER BY name",
    )?;
    let rows = st.query_map(CALENDAR_TABLES, |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Create any missing trigger. Idempotent; run after migrations.
pub fn install(c: &Connection) -> AppResult<()> {
    let mut sql = String::new();
    for table in watched_tables(c)? {
        for op in ["INSERT", "UPDATE", "DELETE"] {
            sql.push_str(&format!(
                "CREATE TRIGGER IF NOT EXISTS \"connector_watch_{table}_{op}\" AFTER {op} ON \"{table}\" BEGIN {BUMP} END;\n"
            ));
        }
    }
    sql.push_str(&format!(
        "CREATE TRIGGER IF NOT EXISTS connector_watch_settings_INSERT AFTER INSERT ON settings
           WHEN NEW.key LIKE 'study.%' BEGIN {BUMP} END;
         CREATE TRIGGER IF NOT EXISTS connector_watch_settings_UPDATE AFTER UPDATE ON settings
           WHEN NEW.key LIKE 'study.%' OR OLD.key LIKE 'study.%' BEGIN {BUMP} END;
         CREATE TRIGGER IF NOT EXISTS connector_watch_settings_DELETE AFTER DELETE ON settings
           WHEN OLD.key LIKE 'study.%' BEGIN {BUMP} END;"
    ));
    let tx = c.unchecked_transaction()?;
    tx.execute_batch(&sql)?;
    tx.commit()?;
    Ok(())
}

/// The counter; changes whenever a write may have changed the snapshot.
pub fn version(c: &Connection) -> AppResult<i64> {
    Ok(c.query_row("SELECT v FROM connector_data_version WHERE id = 1", [], |r| r.get(0))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::settings;
    use crate::modules::connector::config;

    #[test]
    fn only_writes_the_snapshot_reads_bump_the_version() {
        let db = crate::modules::test_db();
        let v = || db.read_with(version).unwrap();
        let start = v();

        db.with(|c| {
            settings::put(c, config::KEY_LAST_HASH, &"abc")?;
            settings::put(c, "agents.some_flag", &true)?;
            c.execute(
                "INSERT INTO notes_pages(id, created_at, updated_at) VALUES ('p1', '2026-01-01', '2026-01-01')",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        assert_eq!(v(), start, "unrelated writes and the connector's bookkeeping");

        db.with(|c| settings::put(c, "study.timezone", &"America/New_York")).unwrap();
        assert_eq!(v(), start + 1, "a study setting");

        db.with(|c| Ok(c.execute("INSERT INTO study_courses(name) VALUES ('Physics')", [])?)).unwrap();
        assert_eq!(v(), start + 2, "a study row");

        db.with(|c| Ok(c.execute("UPDATE study_courses SET archived = 1", [])?)).unwrap();
        assert_eq!(v(), start + 3, "an edit");

        db.with(|c| Ok(c.execute("DELETE FROM study_courses", [])?)).unwrap();
        assert_eq!(v(), start + 4, "a bulk delete");

        db.with(|c| Ok(c.execute("INSERT INTO integrations_google_accounts(email) VALUES ('a@example.com')", [])?))
            .unwrap();
        assert_eq!(v(), start + 5, "a calendar table");
    }

    #[test]
    fn install_is_idempotent() {
        let db = crate::modules::test_db();
        db.with(|c| install(c)).unwrap();
        let start = db.read_with(version).unwrap();
        db.with(|c| Ok(c.execute("INSERT INTO study_meta(key, value) VALUES ('k', 'v')", [])?)).unwrap();
        assert_eq!(db.read_with(version).unwrap(), start + 1, "one trigger per table and operation");
    }
}
