pub mod agents;
pub mod ambient;
pub mod backup;
pub mod connector;
pub mod home;
pub mod integrations;
pub mod notes;
pub mod storage;
pub mod study;
pub mod workouts;

use crate::core::db::Migration;

/// Every migration set in the order they run. Home adds indexes on the
/// other modules' tables, so it runs last.
pub const MIGRATIONS: &[&[Migration]] = &[
    crate::core::MIGRATIONS,
    agents::MIGRATIONS,
    notes::MIGRATIONS,
    study::MIGRATIONS,
    workouts::MIGRATIONS,
    integrations::MIGRATIONS,
    connector::MIGRATIONS,
    backup::MIGRATIONS,
    storage::MIGRATIONS,
    home::MIGRATIONS,
];

/// An in-memory database with every module's tables, for unit tests.
#[cfg(test)]
pub fn test_db() -> crate::core::db::Db {
    let db = crate::core::db::Db::open_in_memory().unwrap();
    db.migrate(MIGRATIONS).unwrap();
    db.with(|c| connector::watch::install(c)).unwrap();
    db
}

/// [`test_db`] as a bare connection (foreign keys on), for code that takes `&Connection`.
#[cfg(test)]
pub fn test_conn() -> rusqlite::Connection {
    let c = rusqlite::Connection::open_in_memory().unwrap();
    c.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    for m in MIGRATIONS.iter().flat_map(|s| s.iter()) {
        c.execute_batch(m.sql).unwrap();
    }
    c
}

/// Run every migration on a copy of a real database and check the new ones
/// kept its data. Opt-in: `DOSSIER_DB_COPY=/path/to/copy.sqlite3 cargo test -- --ignored migrate_real_copy`.
#[cfg(test)]
#[test]
#[ignore]
fn migrate_real_copy() {
    let Ok(path) = std::env::var("DOSSIER_DB_COPY") else { return };
    let db = crate::core::db::Db::open(std::path::Path::new(&path)).unwrap();
    let count = |sql: &str| db.with(|c| Ok(c.query_row(sql, [], |r| r.get::<_, i64>(0))?)).unwrap();
    let before = (
        count("SELECT COUNT(*) FROM agents_mail_rule_threads") + count("SELECT COUNT(*) FROM agents_dependabot_threads")
            + count("SELECT COUNT(*) FROM agents_ci_repos WHERE thread_id IS NOT NULL"),
        count("SELECT COUNT(*) FROM notes_pages WHERE deleted_at IS NOT NULL"),
        count("SELECT COUNT(*) FROM notes_pages"),
    );
    let sat_before: Vec<(String, i64)> = db
        .with(|c| {
            let mut st = c.prepare("SELECT section, count FROM study_sat_counts ORDER BY section")?;
            let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .unwrap();
    let applied = db.migrate(MIGRATIONS).unwrap();
    db.with(|c| crate::modules::connector::watch::install(c)).unwrap();
    let v0 = db.with(|c| crate::modules::connector::watch::version(c)).unwrap();
    db.with(|c| Ok(c.execute("UPDATE study_days SET absent = absent WHERE rowid IN (SELECT rowid FROM study_days LIMIT 1)", [])?)).unwrap();
    println!("connector watch: version {v0} -> {}", db.with(|c| crate::modules::connector::watch::version(c)).unwrap());
    println!("applied {applied} migrations");
    // Standing threads now include more kinds (schedules), so the old
    // per-source mappings are a floor, not an exact count.
    assert!(count("SELECT COUNT(*) FROM agents_standing_threads") >= before.0, "every mapping copied");
    assert_eq!(count("SELECT COUNT(*) FROM notes_pages WHERE trash_batch IS NOT NULL"), before.1, "every trashed page batched");
    assert_eq!(count("SELECT COUNT(*) FROM notes_pages"), before.2, "no pages lost");
    for (section, total) in sat_before {
        let now = db
            .with(|c| Ok(c.query_row("SELECT MAX(0, COALESCE(SUM(delta), 0)) FROM study_sat_count_log WHERE section = ?1", [&section], |r| r.get::<_, i64>(0))?))
            .unwrap();
        assert_eq!(now, total, "SAT count for {section} unchanged");
    }

    // The one-time transcript upgrade that agents::setup runs at launch.
    let events_before = count("SELECT COUNT(*) FROM agents_events");
    let bytes_before = count("SELECT COALESCE(SUM(LENGTH(json)), 0) FROM agents_events");
    let runs_with_events = count("SELECT COUNT(DISTINCT run_id) FROM agents_events");
    let rewritten = crate::modules::agents::transcript_upgrade::run_once(&db).unwrap();
    let bytes_after = count("SELECT COALESCE(SUM(LENGTH(json)), 0) FROM agents_events");
    println!(
        "transcript upgrade: rewrote {rewritten} rows, {events_before} events, {bytes_before} -> {bytes_after} bytes, {} items",
        count("SELECT COUNT(*) FROM agents_items")
    );
    assert_eq!(count("SELECT COUNT(*) FROM agents_events"), events_before, "no event rows lost");
    assert!(bytes_after <= bytes_before, "capping never grows the transcript");
    assert_eq!(count("SELECT COUNT(DISTINCT run_id) FROM agents_items"), runs_with_events, "every run with events has items");
    assert_eq!(crate::modules::agents::transcript_upgrade::run_once(&db).unwrap(), 0, "second launch does nothing");
    let file_size = || count("SELECT page_count * page_size FROM pragma_page_count(), pragma_page_size()");
    let size_before = file_size();
    let today = chrono::Utc::now().date_naive();
    let vacuumed = db.with(|c| crate::modules::agents::transcript_vacuum::after_upgrade(c, rewritten, today)).unwrap();
    println!("vacuum ran: {vacuumed}, {size_before} -> {} bytes", file_size());
    assert!(!db.with(|c| crate::modules::agents::transcript_vacuum::after_upgrade(c, 0, today)).unwrap(), "and only once");
    assert_eq!(db.with(|c| Ok(c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))?)).unwrap(), "ok");
}
