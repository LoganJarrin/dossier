//! In-memory access-token cache. Refresh tokens stay in the keychain; access
//! tokens live only in this process and are refreshed on demand.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use chrono::{DateTime, Duration, Utc};

use super::oauth::{self, ClientCreds};
use crate::core::error::{AppError, AppResult};
use crate::core::secrets;

/// Treat a token as stale this long before Google says it expires.
const SKEW_SECS: i64 = 60;
/// Google's default when `expires_in` is missing.
const DEFAULT_TTL_SECS: i64 = 3600;

#[derive(Clone)]
struct Cached {
    token: String,
    expires_at: DateTime<Utc>,
}

static CACHE: LazyLock<Mutex<HashMap<String, Cached>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// One refresh at a time per account.
static FLIGHTS: LazyLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// Bumped by `forget`, so a refresh that started before it is not cached.
static GENERATIONS: LazyLock<Mutex<HashMap<String, u64>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn expiry_from(now: DateTime<Utc>, expires_in: Option<i64>) -> DateTime<Utc> {
    let secs = expires_in.filter(|s| *s > 0).unwrap_or(DEFAULT_TTL_SECS);
    now + Duration::seconds(secs)
}

pub fn is_fresh(expires_at: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    now + Duration::seconds(SKEW_SECS) < expires_at
}

pub fn remember(email: &str, token: String, expires_in: Option<i64>) {
    let entry = Cached { token, expires_at: expiry_from(Utc::now(), expires_in) };
    if let Ok(mut map) = CACHE.lock() {
        map.insert(email.to_string(), entry);
    }
}

pub fn forget(email: &str) {
    if let Ok(mut gens) = GENERATIONS.lock() {
        *gens.entry(email.to_string()).or_default() += 1;
    }
    if let Ok(mut map) = CACHE.lock() {
        map.remove(email);
    }
}

fn generation(email: &str) -> u64 {
    GENERATIONS.lock().map(|g| g.get(email).copied().unwrap_or(0)).unwrap_or(0)
}

/// Cache a refreshed token unless the account was forgotten since `gen`.
fn remember_if_current(email: &str, gen: u64, token: String, expires_in: Option<i64>) -> bool {
    // Held while inserting so a concurrent `forget` lands before or after, never between.
    let Ok(gens) = GENERATIONS.lock() else { return false };
    if gens.get(email).copied().unwrap_or(0) != gen {
        return false;
    }
    remember(email, token, expires_in);
    drop(gens);
    true
}

fn flight(email: &str) -> Arc<tokio::sync::Mutex<()>> {
    match FLIGHTS.lock() {
        Ok(mut map) => map.entry(email.to_string()).or_default().clone(),
        Err(_) => Arc::new(tokio::sync::Mutex::new(())),
    }
}

fn cached(email: &str) -> Option<String> {
    let map = CACHE.lock().ok()?;
    let c = map.get(email)?;
    is_fresh(c.expires_at, Utc::now()).then(|| c.token.clone())
}

/// A valid access token for `email`, refreshing through Google if needed.
pub async fn access_token(email: &str) -> AppResult<String> {
    if let Some(t) = cached(email) {
        return Ok(t);
    }
    let flight = flight(email);
    let _turn = flight.lock().await;
    // Another caller may have refreshed while this one waited.
    if let Some(t) = cached(email) {
        return Ok(t);
    }
    let gen = generation(email);
    let name = oauth::refresh_secret_name(email);
    let (creds, refresh): (ClientCreds, Option<String>) = tokio::task::spawn_blocking(move || {
        Ok::<_, AppError>((oauth::load_creds()?, secrets::get(&name)?))
    })
    .await??;
    // `None` is a genuine "no entry"; a keychain denial surfaced as an error above.
    let refresh = refresh.ok_or_else(oauth::reauth_error)?;
    let tok = oauth::post_token(&oauth::refresh_form(&creds, &refresh)).await?;
    // Disconnected while refreshing: the account is gone, so don't hand out or keep its token.
    if !remember_if_current(email, gen, tok.access_token.clone(), tok.expires_in) {
        return Err(oauth::reauth_error());
    }
    Ok(tok.access_token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freshness_respects_skew() {
        let now = Utc::now();
        assert!(is_fresh(now + Duration::seconds(120), now));
        assert!(!is_fresh(now + Duration::seconds(30), now));
        assert!(!is_fresh(now - Duration::seconds(1), now));
    }

    #[test]
    fn expiry_defaults_to_an_hour() {
        let now = Utc::now();
        assert_eq!(expiry_from(now, Some(100)), now + Duration::seconds(100));
        assert_eq!(expiry_from(now, None), now + Duration::seconds(3600));
        assert_eq!(expiry_from(now, Some(0)), now + Duration::seconds(3600));
    }

    #[test]
    fn cache_round_trip() {
        remember("t@x.com", "tok".into(), Some(3600));
        assert_eq!(cached("t@x.com").as_deref(), Some("tok"));
        forget("t@x.com");
        assert!(cached("t@x.com").is_none());
    }

    #[test]
    fn a_refresh_started_before_forget_is_not_cached() {
        let gen = generation("g@x.com");
        forget("g@x.com");
        assert!(!remember_if_current("g@x.com", gen, "old".into(), Some(3600)));
        assert!(cached("g@x.com").is_none());
        let gen = generation("g@x.com");
        assert!(remember_if_current("g@x.com", gen, "new".into(), Some(3600)));
        assert_eq!(cached("g@x.com").as_deref(), Some("new"));
    }
}
