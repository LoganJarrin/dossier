//! One publish: build the snapshot, skip it when nothing changed since the
//! last successful push to the same endpoint, else POST it with the bearer
//! secret and record the outcome. Never logs the body or the secret.

use std::sync::atomic::{AtomicU64, Ordering};
use chrono::Utc;

use super::config::{self, LastPush};
use super::{snapshot, watch};
use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;
use crate::core::http;

const SERVICE: &str = "Your Dossier connector";

/// Whether to send a freshly built snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Push,
    Skip,
}

/// Skip only when the content hash matches the last pushed one and the push
/// was not forced ("Push now" always sends).
pub fn decide(last_hash: Option<&str>, hash: &str, force: bool) -> Decision {
    if !force && last_hash == Some(hash) {
        Decision::Skip
    } else {
        Decision::Push
    }
}

/// What one attempt came to.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Pushed { bytes: usize },
    Unchanged,
}

struct Prepared {
    endpoint: String,
    hash: String,
    body: Vec<u8>,
    decision: Decision,
    /// `watch::version` when the snapshot was read.
    seen: i64,
}

/// Read everything in one read transaction on the reader connection, so the
/// version and the rows agree; hash and encode (up to 1 MB) off the lock.
async fn prepare(db: &Db, force: bool) -> AppResult<Prepared> {
    let (endpoint, snap, last_hash, seen) = db
        .read(|c| {
            let tx = c.unchecked_transaction()?;
            let seen = watch::version(&tx)?;
            let endpoint = config::endpoint(&tx);
            if endpoint.is_empty() {
                return Err(AppError::invalid("Add your connector's address in Settings first."));
            }
            let snap = snapshot::build(&tx, Utc::now())?;
            Ok((endpoint, snap, config::last_hash(&tx), seen))
        })
        .await?;
    tokio::task::spawn_blocking(move || {
        let hash = snapshot::content_hash(&snap, &endpoint)?;
        let (_, body) = snapshot::fit(snap, snapshot::MAX_BYTES)?;
        let decision = decide(last_hash.as_deref(), &hash, force);
        Ok(Prepared { endpoint, hash, body, decision, seen })
    })
    .await?
}

async fn send(endpoint: &str, secret: &str, body: Vec<u8>) -> AppResult<()> {
    let req = http::API
        .post(config::ingest_url(endpoint))
        .bearer_auth(secret)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body);
    http::send(SERVICE, req).await.map(|_| ())
}

async fn record(db: &Db, entry: LastPush) -> AppResult<()> {
    db.call(move |c| crate::core::settings::put(c, config::KEY_LAST_PUSH, &serde_json::to_value(&entry)?)).await
}

/// Build and (when needed) send one snapshot, recording the result. Also
/// returns the `watch::version` the snapshot was read at, for the engine to
/// treat as seen; the connector's own bookkeeping doesn't move it, and a write
/// during the push does, so that write still counts as a change.
pub async fn publish(db: &Db, force: bool) -> AppResult<(Outcome, i64)> {
    let res = publish_inner(db, force).await;
    let entry = match &res {
        Ok((Outcome::Unchanged, seen)) => return Ok((Outcome::Unchanged, *seen)),
        Ok((Outcome::Pushed { bytes }, _)) => LastPush {
            at: now_rfc3339(),
            ok: true,
            message: format!("Sent {} KB of study and calendar data.", bytes.div_ceil(1000)),
            bytes: Some(*bytes),
        },
        Err(e) => LastPush { at: now_rfc3339(), ok: false, message: e.to_string(), bytes: None },
    };
    if let Err(e) = record(db, entry).await {
        log::warn!("connector: could not record the push result: {e}");
    }
    res
}

/// Bumped by `forget_hash`; a push started before a bump doesn't record its hash.
static FORGOTTEN: AtomicU64 = AtomicU64::new(0);

/// The outcome plus the version the snapshot was read at.
async fn publish_inner(db: &Db, force: bool) -> AppResult<(Outcome, i64)> {
    let forgotten = FORGOTTEN.load(Ordering::SeqCst);
    let p = prepare(db, force).await?;
    let seen = p.seen;
    if p.decision == Decision::Skip {
        return Ok((Outcome::Unchanged, seen));
    }
    let secret = tokio::task::spawn_blocking(config::load_secret)
        .await??
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::invalid("Generate a push secret in Settings first."))?;
    let bytes = p.body.len();
    send(&p.endpoint, &secret, p.body).await?;
    let hash = p.hash;
    db.call(move |c| {
        // A secret or endpoint change while this push was in flight
        // forgot the hash on purpose; don't write it back.
        if FORGOTTEN.load(Ordering::SeqCst) == forgotten {
            crate::core::settings::put(c, config::KEY_LAST_HASH, &serde_json::json!(hash))?;
        }
        Ok(())
    })
    .await?;
    log::info!("connector: pushed a {bytes}-byte snapshot");
    Ok((Outcome::Pushed { bytes }, seen))
}

/// Forget the last hash so the next tick sends even if nothing changed
/// (after a new secret or endpoint the server may have nothing yet).
pub async fn forget_hash(db: &Db) -> AppResult<()> {
    db.call(|c| {
        FORGOTTEN.fetch_add(1, Ordering::SeqCst);
        c.execute("DELETE FROM settings WHERE key = ?1", [config::KEY_LAST_HASH])?;
        Ok(())
    })
    .await
}

#[cfg(test)]
#[path = "push_tests.rs"]
mod tests;
