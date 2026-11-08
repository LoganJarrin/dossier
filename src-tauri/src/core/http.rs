//! Shared HTTP clients and response checking for integrations.

use std::sync::LazyLock;
use std::time::Duration;

use reqwest::{Client, RequestBuilder, Response};
use serde::de::DeserializeOwned;

use crate::core::error::{AppError, AppResult};

const USER_AGENT: &str = concat!("Dossier/", env!("CARGO_PKG_VERSION"), " (personal desktop app)");

/// API client: 30 s total, 10 s connect, gzip on.
pub static API: LazyLock<Client> = LazyLock::new(|| build(Duration::from_secs(30)));

/// Feed client: 15 s timeouts as feeds are many and optional.
pub static FEEDS: LazyLock<Client> = LazyLock::new(|| build(Duration::from_secs(15)));

fn build(timeout: Duration) -> Client {
    Client::builder()
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(10).min(timeout))
        .gzip(true)
        .user_agent(USER_AGENT)
        .build()
        .unwrap_or_else(|_| Client::new())
}

/// Send and turn non-2xx into a readable `AppError::External`.
pub async fn send(service: &str, req: RequestBuilder) -> AppResult<Response> {
    let res = req
        .send()
        .await
        .map_err(|e| AppError::External(format!("{service} is unreachable: {}", without_url(&e))))?;
    let status = res.status();
    if status.is_success() || status == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(res);
    }
    let body = res.text().await.unwrap_or_default();
    Err(AppError::External(format!(
        "{service} answered HTTP {}: {}",
        status.as_u16(),
        error_detail(&body)
    )))
}

pub async fn get_json<T: DeserializeOwned>(service: &str, req: RequestBuilder) -> AppResult<T> {
    let res = send(service, req).await?;
    res.json::<T>()
        .await
        .map_err(|e| AppError::External(format!("{service} sent an unexpected reply: {}", without_url(&e))))
}

/// Errors from reqwest include the URL, which may hold query tokens; drop it.
fn without_url(e: &reqwest::Error) -> String {
    let mut s = e.to_string();
    if let Some(url) = e.url() {
        s = s.replace(url.as_str(), "<url>");
    }
    s
}

/// Pull a short message out of a JSON error body (Google, Cal.com, Apple's
/// JSON:API `errors` list) or text.
pub fn error_detail(body: &str) -> String {
    let parsed: Option<serde_json::Value> = serde_json::from_str(body).ok();
    let msg = parsed.as_ref().and_then(|v| {
        let e = v.get("error")?;
        e.get("message")
            .and_then(|m| m.as_str())
            .or_else(|| v.get("error_description").and_then(|m| m.as_str()))
            .or_else(|| e.as_str())
            .map(str::to_string)
    });
    let msg = msg.or_else(|| {
        let e = parsed.as_ref()?.get("errors")?.as_array()?.first()?;
        e.get("detail").or_else(|| e.get("title")).and_then(|m| m.as_str()).map(str::to_string)
    });
    let raw = msg.unwrap_or_else(|| body.trim().to_string());
    crate::core::text::truncate_chars(&raw, 200)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_error_messages() {
        assert_eq!(error_detail(r#"{"error":{"code":401,"message":"Invalid Credentials"}}"#), "Invalid Credentials");
        assert_eq!(error_detail(r#"{"error":"invalid_grant","error_description":"Token has been expired"}"#), "Token has been expired");
        assert_eq!(error_detail("plain failure"), "plain failure");
        assert_eq!(
            error_detail(r#"{"errors":[{"status":"401","code":"NOT_AUTHORIZED","title":"Authentication credentials are missing or invalid.","detail":"Provide a properly configured and signed bearer token."}]}"#),
            "Provide a properly configured and signed bearer token."
        );
    }

    /// Every HTTPS client (reqwest, tokio-postgres-rustls) uses rustls with
    /// aws-lc-rs; with `prefer-post-quantum` the hybrid X25519MLKEM768 key
    /// exchange is offered first, so servers that support it negotiate it.
    #[test]
    fn tls_offers_post_quantum_key_exchange_first() {
        let provider = rustls::crypto::aws_lc_rs::default_provider();
        assert_eq!(provider.kx_groups[0].name(), rustls::NamedGroup::X25519MLKEM768);
    }
}
