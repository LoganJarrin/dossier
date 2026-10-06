use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use rusqlite::{Connection, OpenFlags};

use super::error::{AppError, AppResult};

/// A named, append-only migration. Names are globally unique and prefixed with
/// the owning module (`agents_001_repos`), so modules can add migrations in
/// parallel branches without fighting over a shared version number.
pub struct Migration {
    pub name: &'static str,
    pub sql: &'static str,
}

/// Shared handle to the SQLite database: one writer connection and, for a file
/// database, one read-only connection. WAL lets the reader see the last commit
/// while the writer is mid-transaction, so `read` never queues behind writes.
/// Work runs on the blocking pool so commands never hold the async runtime
/// while SQLite is busy.
#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
    /// Opened by `migrate`, so it never sees a half-migrated schema. Stays
    /// empty for in-memory databases (a second connection would be a separate,
    /// empty database); `read` then uses the writer with `query_only` on, so
    /// tests still catch a write on a read path.
    reader: Arc<OnceLock<Mutex<Connection>>>,
    path: Option<Arc<PathBuf>>,
}

fn lock(m: &Mutex<Connection>) -> AppResult<MutexGuard<'_, Connection>> {
    m.lock().map_err(|_| AppError::Internal("database lock poisoned".into()))
}

impl Db {
    pub fn open(path: &Path) -> AppResult<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path)?;
        Self::configure(&conn)?;
        Ok(Self { conn: Arc::new(Mutex::new(conn)), reader: Arc::default(), path: Some(Arc::new(path.to_path_buf())) })
    }

    /// In-memory database for unit tests.
    #[cfg(test)]
    pub fn open_in_memory() -> AppResult<Self> {
        let conn = Connection::open_in_memory()?;
        Self::configure(&conn)?;
        Ok(Self { conn: Arc::new(Mutex::new(conn)), reader: Arc::default(), path: None })
    }

    fn configure(conn: &Connection) -> AppResult<()> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;",
        )?;
        Self::tune(conn)
    }

    /// Reads through mmap skip a copy into SQLite's page cache. Mapped pages
    /// are file-backed, so on this 8 GB Mac the kernel can drop them under
    /// pressure instead of swapping them; 128 MB covers the whole file with
    /// room to grow. Sorts and temp indexes stay in memory (they are small).
    fn tune(conn: &Connection) -> AppResult<()> {
        conn.execute_batch(
            "PRAGMA mmap_size = 134217728;
             PRAGMA temp_store = MEMORY;",
        )?;
        Ok(())
    }

    fn open_reader(&self) -> AppResult<()> {
        let Some(path) = &self.path else { return Ok(()) };
        if self.reader.get().is_some() {
            return Ok(());
        }
        let conn = Connection::open_with_flags(path.as_path(), OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        conn.execute_batch(
            "PRAGMA busy_timeout = 5000;
             PRAGMA query_only = ON;",
        )?;
        Self::tune(&conn)?;
        let _ = self.reader.set(Mutex::new(conn));
        Ok(())
    }

    /// Run `f` with the connection on the blocking thread pool.
    pub async fn call<T, F>(&self, f: F) -> AppResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> AppResult<T> + Send + 'static,
    {
        let conn = self.conn.clone();
        tokio::task::spawn_blocking(move || {
            let mut guard = conn
                .lock()
                .map_err(|_| AppError::Internal("database lock poisoned".into()))?;
            f(&mut guard)
        })
        .await?
    }

    /// Synchronous access for setup code and tests.
    pub fn with<T>(&self, f: impl FnOnce(&mut Connection) -> AppResult<T>) -> AppResult<T> {
        let mut guard = lock(&self.conn)?;
        f(&mut guard)
    }

    /// Run a read-only `f` on the reader connection on the blocking thread
    /// pool. Each statement sees the latest commit; wrap several in
    /// `unchecked_transaction` when they must agree with each other.
    pub async fn read<T, F>(&self, f: F) -> AppResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&Connection) -> AppResult<T> + Send + 'static,
    {
        let db = self.clone();
        tokio::task::spawn_blocking(move || db.read_with(f)).await?
    }

    /// Synchronous [`Db::read`].
    pub fn read_with<T>(&self, f: impl FnOnce(&Connection) -> AppResult<T>) -> AppResult<T> {
        if let Some(reader) = self.reader.get() {
            let guard = lock(reader)?;
            return f(&guard);
        }
        let guard = lock(&self.conn)?;
        guard.execute_batch("PRAGMA query_only = ON;")?;
        let res = f(&guard);
        let off = guard.execute_batch("PRAGMA query_only = OFF;");
        let value = res?;
        off?;
        Ok(value)
    }

    /// Apply every migration that has not run yet, each in its own transaction.
    pub fn migrate(&self, sets: &[&[Migration]]) -> AppResult<usize> {
        self.with(|conn| {
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS _migrations (
                    name TEXT PRIMARY KEY,
                    applied_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
                 );",
            )?;
            let mut applied = 0;
            for m in sets.iter().flat_map(|s| s.iter()) {
                let done: bool = conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM _migrations WHERE name = ?1)",
                    [m.name],
                    |r| r.get(0),
                )?;
                if done {
                    continue;
                }
                let tx = conn.transaction()?;
                tx.execute_batch(m.sql)
                    .map_err(|e| AppError::Internal(format!("migration {} failed: {e}", m.name)))?;
                tx.execute("INSERT INTO _migrations(name) VALUES (?1)", [m.name])?;
                tx.commit()?;
                applied += 1;
            }
            Ok(applied)
        })
        .and_then(|applied| {
            self.open_reader()?;
            Ok(applied)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &[Migration] = &[Migration { name: "t_001", sql: "CREATE TABLE t(x INTEGER);" }];

    #[test]
    fn migrations_apply_once() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(db.migrate(&[A]).unwrap(), 1);
        assert_eq!(db.migrate(&[A]).unwrap(), 0);
    }

    fn remove(path: &Path) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    fn temp_db(name: &str) -> (Db, PathBuf) {
        let path = std::env::temp_dir().join(format!("dossier-db-{name}-{}.sqlite3", std::process::id()));
        remove(&path);
        let db = Db::open(&path).unwrap();
        db.migrate(&[A]).unwrap();
        (db, path)
    }

    fn count(c: &Connection) -> AppResult<i64> {
        Ok(c.query_row("SELECT COUNT(*) FROM t", [], |r| r.get(0))?)
    }

    #[test]
    fn reader_sees_committed_writes_and_cannot_write() {
        let (db, path) = temp_db("reader-sees");
        assert!(db.reader.get().is_some(), "migrate opens the reader");
        db.with(|c| Ok(c.execute("INSERT INTO t(x) VALUES (7)", [])?)).unwrap();
        assert_eq!(db.read_with(count).unwrap(), 1);
        assert!(db.read_with(|c| Ok(c.execute("INSERT INTO t(x) VALUES (8)", [])?)).is_err());
        drop(db);
        remove(&path);
    }

    #[tokio::test]
    async fn reads_do_not_wait_for_a_writer_transaction() {
        let (db, path) = temp_db("reader-nowait");
        let (held_tx, held_rx) = std::sync::mpsc::channel::<()>();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let w = db.clone();
        let writer = std::thread::spawn(move || {
            w.with(|c| {
                let tx = c.transaction()?;
                tx.execute("INSERT INTO t(x) VALUES (1)", [])?;
                held_tx.send(()).unwrap();
                release_rx.recv().unwrap();
                tx.commit()?;
                Ok(())
            })
            .unwrap();
        });
        held_rx.recv().unwrap();
        let read = tokio::time::timeout(std::time::Duration::from_secs(5), db.read(count)).await;
        release_tx.send(()).unwrap();
        writer.join().unwrap();
        assert_eq!(read.expect("read waited for the writer").unwrap(), 0, "the uncommitted row is not visible");
        assert_eq!(db.read_with(count).unwrap(), 1, "the commit is visible");
        drop(db);
        remove(&path);
    }

    #[test]
    fn in_memory_reads_use_the_writer_and_refuse_writes() {
        let db = Db::open_in_memory().unwrap();
        db.migrate(&[A]).unwrap();
        db.with(|c| Ok(c.execute("INSERT INTO t(x) VALUES (1)", [])?)).unwrap();
        assert_eq!(db.read_with(count).unwrap(), 1);
        assert!(db.read_with(|c| Ok(c.execute("INSERT INTO t(x) VALUES (2)", [])?)).is_err());
        db.with(|c| Ok(c.execute("INSERT INTO t(x) VALUES (3)", [])?)).expect("query_only is turned off again");
        assert_eq!(db.read_with(count).unwrap(), 2);
    }
}
