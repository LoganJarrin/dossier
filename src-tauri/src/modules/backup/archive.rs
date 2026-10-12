//! File work for backups (blocking; call from `spawn_blocking`): a consistent
//! snapshot with `VACUUM INTO`, zipping it, listing and pruning a folder of
//! archives, and extracting one for a restore.
//!
//! `VACUUM INTO` runs on its own connection inside one read transaction, so
//! the copy is consistent while the app keeps writing through WAL. The
//! keychain is never touched: API keys and OAuth refresh tokens live only in
//! the OS keychain (`core::secrets`), not in SQLite, so they are never in a
//! backup.

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::{naming, retention};
use crate::core::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BackupFile {
    pub name: String,
    pub day: String,
    pub bytes: u64,
    /// When the archive was written (RFC 3339 UTC, from the file's mtime).
    pub created_at: String,
}

fn zip_err(e: zip::result::ZipError) -> AppError {
    AppError::Internal(format!("zip: {e}"))
}

fn temp_path(dir: &Path, ext: &str) -> PathBuf {
    dir.join(format!("{}{}{ext}", naming::TEMP_PREFIX, uuid::Uuid::new_v4().simple()))
}

/// Backups hold personal data: owner-only on Unix.
fn restrict(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// `PRAGMA quick_check` on a standalone database file.
pub fn verify_sqlite(path: &Path) -> AppResult<()> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let res: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if res == "ok" {
        Ok(())
    } else {
        Err(AppError::Internal(format!("the backup failed its integrity check: {res}")))
    }
}

/// Snapshot `db_path` into `out_dir/<archive for day>`, replacing an older
/// archive of the same day. Returns the finished archive.
pub fn create(db_path: &Path, out_dir: &Path, day: NaiveDate) -> AppResult<BackupFile> {
    fs::create_dir_all(out_dir)?;
    let raw = temp_path(out_dir, ".sqlite3");
    let part = temp_path(out_dir, ".zip");
    let result: AppResult<BackupFile> = (|| {
        {
            let conn = Connection::open(db_path)?;
            conn.busy_timeout(Duration::from_secs(10))?;
            let target = raw.to_string_lossy().to_string();
            conn.execute("VACUUM INTO ?1", rusqlite::params![target])?;
        }
        verify_sqlite(&raw)?;
        zip_file(&raw, &part, &naming::entry_name(day))?;
        let dest = out_dir.join(naming::archive_name(day));
        fs::rename(&part, &dest)?;
        restrict(&dest)?;
        describe(&dest)?.ok_or_else(|| AppError::Internal("the new backup has an unexpected name".into()))
    })();
    let _ = fs::remove_file(&raw);
    let _ = fs::remove_file(&part);
    result
}

fn zip_file(src: &Path, dest: &Path, entry: &str) -> AppResult<()> {
    let size = fs::metadata(src)?.len();
    let mut zw = ZipWriter::new(BufWriter::new(File::create(dest)?));
    let opts = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .unix_permissions(0o600)
        .large_file(size >= u64::from(u32::MAX));
    zw.start_file(entry, opts).map_err(zip_err)?;
    io::copy(&mut BufReader::new(File::open(src)?), &mut zw)?;
    let mut inner = zw.finish().map_err(zip_err)?;
    inner.flush()?;
    Ok(())
}

/// Unzip the database inside `archive` to `dest` and check it opens cleanly.
pub fn extract(archive: &Path, dest: &Path) -> AppResult<()> {
    let mut zip = ZipArchive::new(File::open(archive)?)
        .map_err(|e| AppError::invalid(format!("that backup is not a readable zip: {e}")))?;
    let index = (0..zip.len())
        .find(|&i| zip.by_index(i).map(|f| f.name().is_ok_and(|n| n.ends_with(naming::ENTRY_SUFFIX))).unwrap_or(false))
        .ok_or_else(|| AppError::invalid("that backup has no database inside it"))?;
    let mut entry = zip.by_index(index).map_err(zip_err)?;
    let mut out = BufWriter::new(File::create(dest)?);
    io::copy(&mut entry, &mut out)?;
    out.flush()?;
    drop(out);
    restrict(dest)?;
    verify_sqlite(dest)
}

/// Read a whole archive (for uploads).
pub fn read_all(path: &Path) -> AppResult<Vec<u8>> {
    let mut buf = Vec::new();
    File::open(path)?.read_to_end(&mut buf)?;
    Ok(buf)
}

/// Metadata for one of our archives, or `None` if `path` is not one.
pub fn describe(path: &Path) -> AppResult<Option<BackupFile>> {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else { return Ok(None) };
    let Some(day) = naming::parse_archive(name) else { return Ok(None) };
    let meta = fs::metadata(path)?;
    if !meta.is_file() {
        return Ok(None);
    }
    let created: DateTime<Utc> = meta.modified().map(DateTime::<Utc>::from).unwrap_or_else(|_| Utc::now());
    Ok(Some(BackupFile {
        name: name.to_string(),
        day: day.format("%Y-%m-%d").to_string(),
        bytes: meta.len(),
        created_at: created.to_rfc3339_opts(SecondsFormat::Secs, true),
    }))
}

/// Our archives in `dir`, newest day first. A missing folder is empty.
pub fn list(dir: &Path) -> AppResult<Vec<BackupFile>> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut out = Vec::new();
    for entry in entries {
        if let Some(f) = describe(&entry?.path())? {
            out.push(f);
        }
    }
    out.sort_by(|a, b| b.day.cmp(&a.day));
    Ok(out)
}

/// Delete archives that retention does not keep, plus stale work files.
/// Touches nothing that is not named like one of ours.
pub fn prune(dir: &Path) -> AppResult<usize> {
    let files = list(dir)?;
    let days: Vec<NaiveDate> = files.iter().filter_map(|f| naming::parse_archive(&f.name)).collect();
    let mut removed = 0;
    for day in retention::select_prune(&days, retention::KEEP_DAILY, retention::KEEP_WEEKLY) {
        fs::remove_file(dir.join(naming::archive_name(day)))?;
        removed += 1;
    }
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().starts_with(naming::TEMP_PREFIX) {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    Ok(removed)
}

/// Copy an archive into another folder (written under a temporary name, then
/// renamed, so a half-copied file never looks like a backup) and prune there.
pub fn copy_to(archive: &Path, folder: &Path) -> AppResult<()> {
    if !folder.is_dir() {
        return Err(AppError::invalid(format!("the folder {} is not available", folder.display())));
    }
    let name = archive.file_name().ok_or_else(|| AppError::Internal("backup has no file name".into()))?;
    let part = temp_path(folder, ".zip");
    let res = fs::copy(archive, &part).and_then(|_| fs::rename(&part, folder.join(name)));
    if let Err(e) = res {
        let _ = fs::remove_file(&part);
        return Err(e.into());
    }
    prune(folder)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dossier-backup-test-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn create_extract_round_trip() {
        let dir = scratch();
        let db = dir.join("dossier.sqlite3");
        let c = Connection::open(&db).unwrap();
        c.execute_batch("PRAGMA journal_mode = WAL; CREATE TABLE t(x TEXT); INSERT INTO t VALUES ('hello');").unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 10, 12).unwrap();
        let out = dir.join("backups");
        let f = create(&db, &out, day).unwrap();
        assert_eq!(f.name, "dossier-2026-10-12.sqlite3.zip");
        assert!(f.bytes > 0);
        assert_eq!(list(&out).unwrap(), vec![f.clone()]);
        let restored = dir.join("restored.sqlite3");
        extract(&out.join(&f.name), &restored).unwrap();
        let r = Connection::open(&restored).unwrap();
        let x: String = r.query_row("SELECT x FROM t", [], |row| row.get(0)).unwrap();
        assert_eq!(x, "hello");
        drop(c);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prune_only_touches_our_files() {
        let dir = scratch();
        let start = NaiveDate::from_ymd_opt(2026, 10, 12).unwrap();
        for i in 0..30 {
            fs::write(dir.join(naming::archive_name(start - chrono::Duration::days(i))), b"x").unwrap();
        }
        fs::write(dir.join("notes.txt"), b"keep me").unwrap();
        fs::write(dir.join(format!("{}stale.zip", naming::TEMP_PREFIX)), b"x").unwrap();
        let removed = prune(&dir).unwrap();
        // 30 days back from Mon 10-12: 14 daily (to 09-29) + one each for weeks 40, 39, 38, 37.
        assert_eq!(removed, 12);
        assert_eq!(list(&dir).unwrap().len(), 18);
        assert!(dir.join("notes.txt").exists());
        assert!(!dir.join(format!("{}stale.zip", naming::TEMP_PREFIX)).exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
