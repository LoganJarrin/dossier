//! Read-only fetch of progress's state straight from its Neon Postgres database:
//! one `SELECT` on `app_state` over TLS. The connection string is used for this
//! call only — it is never stored, logged or echoed back in errors.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tokio::time::timeout;
use tokio_postgres::config::SslMode;

use crate::core::error::{AppError, AppResult};

const TIMEOUT: Duration = Duration::from_secs(20);

pub fn valid_space(space: &str) -> bool {
    !space.is_empty()
        && space.len() <= 64
        && space.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn tls() -> AppResult<tokio_postgres_rustls::MakeRustlsConnect> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| AppError::Internal(format!("TLS setup failed: {e}")))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(tokio_postgres_rustls::MakeRustlsConnect::new(config))
}

/// A readable error that never includes the connection string.
fn pg_error(stage: &str, e: &tokio_postgres::Error) -> AppError {
    match e.as_db_error() {
        Some(db) => AppError::External(format!("Postgres {stage} failed: {}", db.message())),
        None => AppError::External(format!(
            "Could not {stage} the database. Check the connection string and your network."
        )),
    }
}

/// Fetch `app_state.data` for `space` as JSON.
pub async fn fetch_app_state(database_url: &str, space: &str) -> AppResult<Value> {
    if !valid_space(space) {
        return Err(AppError::invalid("The sync space is 1–64 letters, digits, '-' or '_'."));
    }
    let mut config: tokio_postgres::Config = database_url
        .trim()
        .parse()
        .map_err(|_| AppError::invalid("That doesn't look like a Postgres connection string."))?;
    config.ssl_mode(SslMode::Require);
    config.connect_timeout(TIMEOUT);

    let (client, connection) = timeout(TIMEOUT, config.connect(tls()?))
        .await
        .map_err(|_| AppError::External("Timed out connecting to the database.".into()))?
        .map_err(|e| pg_error("connect to", &e))?;
    let driver = tokio::spawn(async move {
        let _ = connection.await;
    });

    let result = timeout(
        TIMEOUT,
        client.query_opt(
            "SELECT data::text, updated_at::text FROM app_state WHERE space = $1",
            &[&space],
        ),
    )
    .await;
    drop(client);
    driver.abort();

    let row = result
        .map_err(|_| AppError::External("Timed out reading from the database.".into()))?
        .map_err(|e| pg_error("query", &e))?
        .ok_or_else(|| AppError::not_found(format!("A saved state for space '{space}'")))?;
    let raw: String = row.get(0);
    Ok(serde_json::from_str(&raw)?)
}
