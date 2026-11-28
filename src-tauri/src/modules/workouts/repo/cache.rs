//! A shared, read-only `Dataset` reused until the next workouts write. Every
//! function that writes a `workouts_*` table holds a `write_guard`, which
//! marks the cache stale before its first statement and again after its last;
//! callers that wrap writes in a transaction call `mark_changed` once more
//! after `commit`. A load may run on a separate read-only connection while a
//! write is in flight, so `load_cached` keeps a result only if the version
//! did not move while it loaded: a load that saw a pre-commit snapshot is
//! never stored.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use rusqlite::Connection;

use super::load::load_dataset;
use crate::core::error::AppResult;
use crate::modules::workouts::model::Dataset;

pub struct DatasetCache {
    version: AtomicU64,
    slot: RwLock<Option<(u64, Arc<Dataset>)>>,
}

impl DatasetCache {
    pub const fn new() -> Self {
        Self { version: AtomicU64::new(0), slot: RwLock::new(None) }
    }

    pub fn mark_changed(&self) {
        self.version.fetch_add(1, Ordering::SeqCst);
    }

    pub fn version(&self) -> u64 {
        self.version.load(Ordering::SeqCst)
    }

    /// The cached Dataset if no write happened since it was loaded, else a
    /// fresh load. Inside a transaction a miss is not stored: the transaction
    /// may still roll back the rows just loaded.
    pub fn get(&self, c: &Connection) -> AppResult<Arc<Dataset>> {
        self.get_with(c, load_dataset)
    }

    fn get_with(&self, c: &Connection, load: impl FnOnce(&Connection) -> AppResult<Dataset>) -> AppResult<Arc<Dataset>> {
        let v = self.version();
        if let Ok(slot) = self.slot.read() {
            if let Some((cached, data)) = slot.as_ref() {
                if *cached == v {
                    return Ok(data.clone());
                }
            }
        }
        let data = Arc::new(load(c)?);
        if c.is_autocommit() && self.version() == v {
            if let Ok(mut slot) = self.slot.write() {
                *slot = Some((v, data.clone()));
            }
        }
        Ok(data)
    }
}

impl Default for DatasetCache {
    fn default() -> Self {
        Self::new()
    }
}

// Tests run one per thread, each on its own in-memory database, so they get a
// cache each; the app has one database and one cache.
#[cfg(not(test))]
static CACHE: DatasetCache = DatasetCache::new();

#[cfg(not(test))]
fn with_cache<T>(f: impl FnOnce(&DatasetCache) -> T) -> T {
    f(&CACHE)
}

#[cfg(test)]
thread_local! {
    static CACHE: DatasetCache = const { DatasetCache::new() };
}

#[cfg(test)]
fn with_cache<T>(f: impl FnOnce(&DatasetCache) -> T) -> T {
    CACHE.with(f)
}

/// Marks the cache stale now and again when dropped. Hold it for the whole
/// body of a function that writes a `workouts_*` table.
#[must_use]
pub struct WriteGuard(());

impl Drop for WriteGuard {
    fn drop(&mut self) {
        mark_changed();
    }
}

pub fn write_guard() -> WriteGuard {
    mark_changed();
    WriteGuard(())
}

/// Call after committing a transaction that wrote a `workouts_*` table.
pub fn mark_changed() {
    with_cache(DatasetCache::mark_changed);
}

#[cfg(test)]
pub fn version() -> u64 {
    with_cache(DatasetCache::version)
}

/// The whole module state, shared. Clone the Dataset to change it.
pub fn load_cached(c: &Connection) -> AppResult<Arc<Dataset>> {
    with_cache(|cache| cache.get(c))
}

#[cfg(test)]
#[path = "cache_tests.rs"]
mod tests;
