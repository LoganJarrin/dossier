//! Restore in two steps, because the live database cannot be swapped while
//! it is open. `prepare` unzips and checks the chosen backup next to the
//! database and writes a marker; Dossier then relaunches, and
//! `apply_pending` (called from `lib.rs` before the database opens) moves the
//! current database aside and puts the restored one in its place.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};

use super::{archive, naming};
use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;

pub const DB_FILE: &str = "dossier.sqlite3";
pub const BACKUPS_DIR: &str = "backups";
const PENDING_DB: &str = "restore-pending.sqlite3";
const MARKER: &str = "restore-pending.json";
/// SQLite keeps these next to a WAL database; they move with it.
const SIDECARS: [&str; 2] = ["-wal", "-shm"];

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Marker {
    name: String,
    prepared_at: String,
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// Unzip `name` from `backups_dir` into place for the next launch.
pub fn prepare(data_dir: &Path, backups_dir: &Path, name: &str) -> AppResult<()> {
    if naming::parse_archive(name).is_none() {
        return Err(AppError::invalid("that is not a Dossier backup file name"));
    }
    let src = backups_dir.join(name);
    if !src.is_file() {
        return Err(AppError::not_found(format!("the backup {name}")));
    }
    let part = data_dir.join(format!("{PENDING_DB}.part"));
    let pending = data_dir.join(PENDING_DB);
    if let Err(e) = archive::extract(&src, &part) {
        let _ = fs::remove_file(&part);
        return Err(e);
    }
    fs::rename(&part, &pending)?;
    let marker = Marker { name: name.to_string(), prepared_at: now_rfc3339() };
    fs::write(data_dir.join(MARKER), serde_json::to_vec(&marker)?)?;
    Ok(())
}

/// Drop a prepared restore (e.g. the relaunch never happened and the user changed their mind).
pub fn cancel(data_dir: &Path) {
    let _ = fs::remove_file(data_dir.join(MARKER));
    let _ = fs::remove_file(data_dir.join(PENDING_DB));
}

/// Whether a restore is waiting for the next launch, and from which backup.
pub fn pending_name(data_dir: &Path) -> Option<String> {
    let raw = fs::read(data_dir.join(MARKER)).ok()?;
    let m: Marker = serde_json::from_slice(&raw).ok()?;
    data_dir.join(PENDING_DB).is_file().then_some(m.name)
}

/// Swap in a prepared restore. Runs before the database is opened. The
/// replaced database (with its WAL files) is kept in `backups/` as
/// `pre-restore-<UTC time>.sqlite3`, so a restore can itself be undone.
/// Returns the name of the restored backup, if one was applied.
pub fn apply_pending(data_dir: &Path) -> AppResult<Option<String>> {
    let marker_path = data_dir.join(MARKER);
    let pending = data_dir.join(PENDING_DB);
    if !marker_path.exists() {
        return Ok(None);
    }
    let name = pending_name(data_dir);
    if name.is_none() {
        cancel(data_dir);
        return Err(AppError::Internal("a restore was prepared but its files are incomplete; nothing was changed".into()));
    }
    let db = data_dir.join(DB_FILE);
    let aside_dir = data_dir.join(BACKUPS_DIR);
    fs::create_dir_all(&aside_dir)?;
    let aside = aside_dir.join(format!("pre-restore-{}.sqlite3", Utc::now().format("%Y%m%dT%H%M%SZ")));
    if let Err(e) = swap(&db, &aside, &pending) {
        // Nothing half-done: the current database is back in place and the
        // restore stays prepared for the next launch.
        return Err(AppError::Internal(format!("the restore could not be swapped in, so the current data was kept: {e}")));
    }
    fs::remove_file(&marker_path)?;
    Ok(name)
}

/// Move the database and its sidecars aside, then the pending file into
/// place. On any failure, every move made so far is undone.
fn swap(db: &Path, aside: &Path, pending: &Path) -> std::io::Result<()> {
    let mut moves: Vec<(PathBuf, PathBuf)> = Vec::new();
    let step = |from: PathBuf, to: PathBuf, moves: &mut Vec<(PathBuf, PathBuf)>| -> std::io::Result<()> {
        fs::rename(&from, &to)?;
        moves.push((from, to));
        Ok(())
    };
    let result = (|| {
        if db.exists() {
            step(db.to_path_buf(), aside.to_path_buf(), &mut moves)?;
        }
        for s in SIDECARS {
            let side = with_suffix(db, s);
            if side.exists() {
                step(side, with_suffix(aside, s), &mut moves)?;
            }
        }
        step(pending.to_path_buf(), db.to_path_buf(), &mut moves)
    })();
    if result.is_err() {
        for (from, to) in moves.iter().rev() {
            if let Err(e) = fs::rename(to, from) {
                log::error!("backup: undoing a restore step failed ({} -> {}): {e}", to.display(), from.display());
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use rusqlite::Connection;

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dossier-restore-test-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn value(db: &Path) -> String {
        let c = Connection::open(db).unwrap();
        c.query_row("SELECT x FROM t", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn prepare_then_apply_swaps_the_database() {
        let dir = scratch();
        let db = dir.join(DB_FILE);
        {
            let c = Connection::open(&db).unwrap();
            c.execute_batch("CREATE TABLE t(x TEXT); INSERT INTO t VALUES ('old');").unwrap();
        }
        let backups = dir.join(BACKUPS_DIR);
        let day = NaiveDate::from_ymd_opt(2026, 10, 12).unwrap();
        let f = archive::create(&db, &backups, day).unwrap();
        {
            let c = Connection::open(&db).unwrap();
            c.execute("UPDATE t SET x = 'new'", []).unwrap();
        }
        assert_eq!(apply_pending(&dir).unwrap(), None);
        prepare(&dir, &backups, &f.name).unwrap();
        assert_eq!(pending_name(&dir).as_deref(), Some(f.name.as_str()));
        assert_eq!(apply_pending(&dir).unwrap().as_deref(), Some(f.name.as_str()));
        assert_eq!(value(&db), "old");
        assert!(pending_name(&dir).is_none());
        let kept: Vec<_> = fs::read_dir(&backups)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("pre-restore-"))
            .collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(value(&kept[0].path()), "new");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_swap_puts_the_current_database_back() {
        let dir = scratch();
        let db = dir.join(DB_FILE);
        {
            let c = Connection::open(&db).unwrap();
            c.execute_batch("CREATE TABLE t(x TEXT); INSERT INTO t VALUES ('current');").unwrap();
        }
        let aside = dir.join("aside.sqlite3");
        assert!(swap(&db, &aside, &dir.join("missing-pending.sqlite3")).is_err());
        assert_eq!(value(&db), "current", "the database is back where it was");
        assert!(!aside.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prepare_rejects_bad_names() {
        let dir = scratch();
        assert!(prepare(&dir, &dir, "../dossier.sqlite3").is_err());
        assert!(prepare(&dir, &dir, "dossier-2026-10-12.sqlite3.zip").is_err()); // missing
        assert!(pending_name(&dir).is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
