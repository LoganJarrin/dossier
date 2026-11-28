//! Shrink the database file after transcript rows were rewritten or deleted.
//! Freed pages stay in the file until a VACUUM rebuilds it. VACUUM needs no
//! open transaction and holds the writer connection while it runs; the file
//! is ~19 MB, so that is well under a second. Runs once after the one-time
//! transcript upgrade, and after a retention prune at most once a week.

use chrono::NaiveDate;
use rusqlite::Connection;

use crate::core::day;
use crate::core::error::AppResult;
use crate::core::settings;

/// Set once the file was vacuumed after the transcript upgrade.
pub const UPGRADE_KEY: &str = "agents.transcripts_vacuumed_v1";
/// `YYYY-MM-DD` of the last vacuum (either kind), for the weekly limit.
pub const LAST_KEY: &str = "agents.transcripts_last_vacuum";
pub const MIN_DAYS_BETWEEN: i64 = 7;

/// After the upgrade: when it just rewrote rows, or when it ran on an earlier
/// launch (before this step existed) and the file was never vacuumed.
pub fn due_after_upgrade(rewritten: usize, already_vacuumed: bool) -> bool {
    rewritten > 0 || !already_vacuumed
}

/// After a retention prune: only when it deleted rows, and at most once per
/// `MIN_DAYS_BETWEEN` days. A missing or unreadable date, or one in the future
/// (the clock moved back), counts as due.
pub fn due_after_prune(deleted: usize, last: Option<&str>, today: NaiveDate) -> bool {
    if deleted == 0 {
        return false;
    }
    match last.and_then(day::parse) {
        None => true,
        Some(d) => !(0..MIN_DAYS_BETWEEN).contains(&day::days_between(d, today)),
    }
}

/// Run from `agents::setup` once `transcript_upgrade::run_once` returned `rewritten`.
pub fn after_upgrade(c: &Connection, rewritten: usize, today: NaiveDate) -> AppResult<bool> {
    let vacuumed = settings::get::<bool>(c, UPGRADE_KEY).unwrap_or(false);
    if !due_after_upgrade(rewritten, vacuumed) {
        return Ok(false);
    }
    vacuum(c, "the transcript upgrade")?;
    settings::put(c, UPGRADE_KEY, &true)?;
    settings::put(c, LAST_KEY, &day::fmt(today))?;
    Ok(true)
}

/// Run by the retention job after a prune that deleted `deleted` rows.
pub fn after_prune(c: &Connection, deleted: usize, today: NaiveDate) -> AppResult<bool> {
    let last = settings::get::<String>(c, LAST_KEY);
    if !due_after_prune(deleted, last.as_deref(), today) {
        return Ok(false);
    }
    vacuum(c, "pruning old transcripts")?;
    settings::put(c, LAST_KEY, &day::fmt(today))?;
    Ok(true)
}

/// VACUUM, then a truncating checkpoint: the database is in WAL mode, where
/// VACUUM writes the rebuilt pages to the `-wal` file, which would otherwise
/// stay about as large as the database.
fn vacuum(c: &Connection, why: &str) -> AppResult<()> {
    let before = file_bytes(c)?;
    c.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
    let after = file_bytes(c)?;
    log::info!("agents: vacuumed the database after {why}: {} KB -> {} KB", before / 1024, after / 1024);
    Ok(())
}

/// Size of the main database file (pages × page size; equal to the file once checkpointed).
fn file_bytes(c: &Connection) -> AppResult<i64> {
    let pages = c.query_row("PRAGMA page_count", [], |r| r.get::<_, i64>(0))?;
    let size = c.query_row("PRAGMA page_size", [], |r| r.get::<_, i64>(0))?;
    Ok(pages * size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        day::parse(s).unwrap()
    }

    #[test]
    fn upgrade_vacuums_when_it_rewrote_rows_or_never_vacuumed() {
        assert!(due_after_upgrade(3, false));
        assert!(due_after_upgrade(3, true), "a fresh rewrite always vacuums");
        assert!(due_after_upgrade(0, false), "upgraded on an earlier launch, never vacuumed");
        assert!(!due_after_upgrade(0, true));
    }

    #[test]
    fn prune_vacuums_only_after_deleting_and_at_most_weekly() {
        let today = d("2026-11-28");
        assert!(!due_after_prune(0, None, today), "nothing deleted");
        assert!(due_after_prune(5, None, today), "never vacuumed");
        assert!(due_after_prune(5, Some("garbage"), today));
        assert!(!due_after_prune(5, Some("2026-11-28"), today), "same day");
        assert!(!due_after_prune(5, Some("2026-11-22"), today), "six days ago");
        assert!(due_after_prune(5, Some("2026-11-21"), today), "seven days ago");
        assert!(due_after_prune(5, Some("2026-12-05"), today), "a date in the future does not block forever");
    }

    #[test]
    fn markers_make_each_vacuum_run_once() {
        let db = crate::modules::test_db();
        let today = d("2026-11-28");
        db.with(|c| {
            assert!(after_upgrade(c, 0, today)?, "first launch with this step");
            assert!(!after_upgrade(c, 0, today)?, "marked");
            assert_eq!(settings::get::<String>(c, LAST_KEY).as_deref(), Some("2026-11-28"));
            assert!(!after_prune(c, 10, d("2026-11-30"))?, "the upgrade vacuum counts for the weekly limit");
            assert!(after_prune(c, 10, d("2026-12-05"))?);
            assert_eq!(settings::get::<String>(c, LAST_KEY).as_deref(), Some("2026-12-05"));
            Ok(())
        })
        .unwrap();
    }
}
