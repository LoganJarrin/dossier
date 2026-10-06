//! Google OAuth for a Desktop client: PKCE + loopback redirect on 127.0.0.1.
//! The `oauth2` crate builds the authorisation URL and PKCE pair; token
//! requests are plain form posts through the shared reqwest client.

use std::time::Duration;

use oauth2::basic::BasicClient;
use oauth2::{AuthUrl, ClientId, CsrfToken, PkceCodeChallenge, PkceCodeVerifier, RedirectUrl, Scope};
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::core::error::{AppError, AppResult};
use crate::core::secrets;
use crate::core::http;

pub const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";
pub const USERINFO_URL: &str = "https://openidconnect.googleapis.com/v1/userinfo";
/// Read-only calendar and mail, plus two narrow write scopes:
/// `calendar.app.created` lets Dossier create its own secondary calendars and
/// manage events only on those, and `drive.file` reaches only files Dossier
/// itself creates (backups). See `scopes` for what older accounts hold.
pub const SCOPES: [&str; 6] = [
    "openid",
    "email",
    "https://www.googleapis.com/auth/calendar.readonly",
    "https://www.googleapis.com/auth/gmail.readonly",
    super::scopes::CALENDAR_APP_CREATED,
    super::scopes::DRIVE_FILE,
];
pub const CLIENT_ID_SECRET: &str = "integrations.google.client_id";
pub const CLIENT_SECRET_SECRET: &str = "integrations.google.client_secret";
pub const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);

pub fn refresh_secret_name(email: &str) -> String {
    format!("integrations.google.{email}")
}

#[derive(Clone)]
pub struct ClientCreds {
    pub id: String,
    pub secret: String,
}

pub fn load_creds() -> AppResult<ClientCreds> {
    let id = secrets::get(CLIENT_ID_SECRET)?;
    let secret = secrets::get(CLIENT_SECRET_SECRET)?;
    match (id, secret) {
        (Some(id), Some(secret)) if !id.is_empty() && !secret.is_empty() => Ok(ClientCreds { id, secret }),
        _ => Err(AppError::invalid(
            "Save your Google OAuth client ID and client secret in Settings before connecting an account.",
        )),
    }
}

pub struct AuthRequest {
    pub url: String,
    pub state: String,
    pub verifier: PkceCodeVerifier,
}

/// Build the consent URL: offline access, PKCE S256, account chooser.
pub fn build_auth_url(client_id: &str, redirect_uri: &str, login_hint: Option<&str>) -> AppResult<AuthRequest> {
    let bad = |e: oauth2::url::ParseError| AppError::Internal(format!("bad OAuth URL: {e}"));
    let client = BasicClient::new(ClientId::new(client_id.to_string()))
        .set_auth_uri(AuthUrl::new(AUTH_URL.to_string()).map_err(bad)?)
        .set_redirect_uri(RedirectUrl::new(redirect_uri.to_string()).map_err(bad)?);
    let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
    let mut req = client
        .authorize_url(CsrfToken::new_random)
        .add_scopes(SCOPES.iter().map(|s| Scope::new((*s).to_string())))
        .set_pkce_challenge(challenge)
        .add_extra_param("access_type", "offline")
        .add_extra_param("prompt", "consent select_account");
    if let Some(hint) = login_hint.filter(|h| !h.is_empty()) {
        req = req.add_extra_param("login_hint", hint.to_string());
    }
    let (url, state) = req.url();
    Ok(AuthRequest { url: url.to_string(), state: state.secret().clone(), verifier })
}

pub fn redirect_uri(port: u16) -> String {
    format!("http://127.0.0.1:{port}/")
}

/// Outcome of one HTTP request hitting the loopback listener.
#[derive(Debug, PartialEq)]
pub enum Callback {
    Code(String),
    Denied(String),
    /// Unrelated request (favicon, wrong state); keep waiting.
    Ignore,
}

/// Interpret the request line `GET /?code=…&state=… HTTP/1.1`.
pub fn parse_callback(request_line: &str, expected_state: &str) -> Callback {
    let mut parts = request_line.split_whitespace();
    let (Some("GET"), Some(target)) = (parts.next(), parts.next()) else {
        return Callback::Ignore;
    };
    let Ok(url) = reqwest::Url::parse(&format!("http://127.0.0.1{target}")) else {
        return Callback::Ignore;
    };
    let get = |k: &str| url.query_pairs().find(|(n, _)| n == k).map(|(_, v)| v.into_owned());
    if get("state").as_deref() != Some(expected_state) {
        return Callback::Ignore;
    }
    if let Some(err) = get("error") {
        return Callback::Denied(err);
    }
    match get("code") {
        Some(code) if !code.is_empty() => Callback::Code(code),
        _ => Callback::Ignore,
    }
}

const DONE_PAGE: &str = "<!doctype html><meta charset=utf-8><title>Dossier</title>\
<body style=\"font:15px system-ui;background:#161719;color:#e7e7ea;display:grid;place-items:center;height:90vh\">\
<p>Dossier is connected. You can close this tab.</p>";
const FAIL_PAGE: &str = "<!doctype html><meta charset=utf-8><title>Dossier</title>\
<body style=\"font:15px system-ui;background:#161719;color:#e7e7ea;display:grid;place-items:center;height:90vh\">\
<p>Google did not grant access. You can close this tab and try again from Dossier.</p>";

async fn respond(stream: &mut tokio::net::TcpStream, status: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.shutdown().await;
}

/// Accept loopback requests until Google redirects back with our state.
pub async fn wait_for_code(listener: TcpListener, expected_state: &str) -> AppResult<String> {
    loop {
        let (mut stream, _) = listener.accept().await?;
        let mut buf = vec![0u8; 8192];
        let mut len = 0;
        while len < buf.len() {
            let read = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut buf[len..])).await;
            match read {
                Ok(Ok(0)) | Err(_) => break,
                Ok(Ok(n)) => len += n,
                Ok(Err(_)) => break,
            }
            if buf[..len].windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
        let text = String::from_utf8_lossy(&buf[..len]);
        let line = text.lines().next().unwrap_or_default();
        match parse_callback(line, expected_state) {
            Callback::Code(code) => {
                respond(&mut stream, "200 OK", DONE_PAGE).await;
                return Ok(code);
            }
            Callback::Denied(err) => {
                respond(&mut stream, "200 OK", FAIL_PAGE).await;
                return Err(AppError::External(format!("Google sign-in was not completed ({err}).")));
            }
            Callback::Ignore => respond(&mut stream, "404 Not Found", "").await,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    #[serde(default)]
    pub expires_in: Option<i64>,
    #[serde(default)]
    pub refresh_token: Option<String>,
    /// Space-separated scopes Google actually granted (the user can untick some).
    #[serde(default)]
    pub scope: Option<String>,
}

pub fn code_form(creds: &ClientCreds, code: &str, verifier: &str, redirect: &str) -> Vec<(&'static str, String)> {
    vec![
        ("grant_type", "authorization_code".into()),
        ("code", code.into()),
        ("code_verifier", verifier.into()),
        ("redirect_uri", redirect.into()),
        ("client_id", creds.id.clone()),
        ("client_secret", creds.secret.clone()),
    ]
}

pub fn refresh_form(creds: &ClientCreds, refresh_token: &str) -> Vec<(&'static str, String)> {
    vec![
        ("grant_type", "refresh_token".into()),
        ("refresh_token", refresh_token.into()),
        ("client_id", creds.id.clone()),
        ("client_secret", creds.secret.clone()),
    ]
}

/// Error raised when Google no longer accepts a refresh token.
pub const RECONNECT_HINT: &str = "Google no longer accepts the saved sign-in; reconnect this account in Settings.";

/// The one error that means "only a fresh sign-in can fix this": Google
/// rejected the refresh token, or the keychain has no token for the account.
/// Network trouble, keychain denials and API errors are transient and never
/// produce it.
pub fn reauth_error() -> AppError {
    AppError::Reauth(RECONNECT_HINT.into())
}

pub async fn post_token(form: &[(&'static str, String)]) -> AppResult<TokenResponse> {
    let res = http::API
        .post(TOKEN_URL)
        .form(form)
        .send()
        .await
        .map_err(|_| AppError::External("Google sign-in is unreachable".into()))?;
    let status = res.status();
    let body = res.text().await.unwrap_or_default();
    if !status.is_success() {
        if body.contains("invalid_grant") {
            return Err(reauth_error());
        }
        return Err(AppError::External(format!("Google sign-in failed: {}", http::error_detail(&body))));
    }
    serde_json::from_str(&body)
        .map_err(|_| AppError::External("Google sign-in returned an unexpected reply".into()))
}

#[derive(Deserialize)]
struct UserInfo {
    email: Option<String>,
}

pub async fn fetch_email(access_token: &str) -> AppResult<String> {
    let info: UserInfo = http::get_json("Google", http::API.get(USERINFO_URL).bearer_auth(access_token)).await?;
    info.email
        .filter(|e| e.contains('@'))
        .map(|e| e.to_lowercase())
        .ok_or_else(|| AppError::External("Google did not share the account email".into()))
}

/// Best effort: a failed revoke still lets the user disconnect locally.
pub async fn revoke(token: &str) {
    let res = http::API.post(REVOKE_URL).form(&[("token", token)]).send().await;
    if let Err(e) = res {
        log::warn!("google revoke failed: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_url_has_pkce_offline_and_scopes() {
        let r = build_auth_url("abc.apps.googleusercontent.com", "http://127.0.0.1:5555/", Some("me@x.com")).unwrap();
        let url = reqwest::Url::parse(&r.url).unwrap();
        assert!(r.url.starts_with(AUTH_URL));
        let q: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(q["client_id"], "abc.apps.googleusercontent.com");
        assert_eq!(q["redirect_uri"], "http://127.0.0.1:5555/");
        assert_eq!(q["response_type"], "code");
        assert_eq!(q["code_challenge_method"], "S256");
        assert!(!q["code_challenge"].is_empty());
        assert_eq!(q["access_type"], "offline");
        assert_eq!(q["prompt"], "consent select_account");
        assert_eq!(q["login_hint"], "me@x.com");
        assert_eq!(q["state"], r.state);
        for s in SCOPES {
            assert!(q["scope"].split(' ').any(|x| x == s), "missing scope {s}");
        }
    }

    #[test]
    fn auth_url_omits_empty_hint() {
        let r = build_auth_url("id", "http://127.0.0.1:1/", Some("")).unwrap();
        assert!(!r.url.contains("login_hint"));
    }

    #[test]
    fn parses_loopback_callbacks() {
        assert_eq!(parse_callback("GET /?state=s1&code=4%2Fabc HTTP/1.1", "s1"), Callback::Code("4/abc".into()));
        assert_eq!(parse_callback("GET /?state=s1&error=access_denied HTTP/1.1", "s1"), Callback::Denied("access_denied".into()));
        assert_eq!(parse_callback("GET /?state=other&code=x HTTP/1.1", "s1"), Callback::Ignore);
        assert_eq!(parse_callback("GET /favicon.ico HTTP/1.1", "s1"), Callback::Ignore);
        assert_eq!(parse_callback("", "s1"), Callback::Ignore);
    }

    #[test]
    fn token_forms_carry_grant_and_client() {
        let c = ClientCreds { id: "id".into(), secret: "sec".into() };
        let f = code_form(&c, "code", "ver", "http://127.0.0.1:1/");
        assert!(f.contains(&("grant_type", "authorization_code".into())));
        assert!(f.contains(&("code_verifier", "ver".into())));
        let r = refresh_form(&c, "rt");
        assert!(r.contains(&("grant_type", "refresh_token".into())));
        assert!(r.contains(&("client_secret", "sec".into())));
    }

    #[test]
    fn only_a_rejected_or_missing_refresh_token_needs_reauth() {
        assert!(reauth_error().needs_reauth());
        assert_eq!(reauth_error().code(), "external", "the webview sees it like any other provider error");
        assert!(!AppError::External(RECONNECT_HINT.into()).needs_reauth(), "decided by type, not by text");
        assert!(!AppError::External("Google sign-in is unreachable".into()).needs_reauth());
        assert!(!AppError::External("Google answered HTTP 403: Gmail API has not been used".into()).needs_reauth());
        assert!(!AppError::Secret("macOS blocked Dossier from reading its saved login.".into()).needs_reauth());
        assert!(!AppError::Invalid("Save your Google OAuth client ID".into()).needs_reauth());
    }

    #[test]
    fn parses_token_response() {
        let t: TokenResponse = serde_json::from_str(r#"{"access_token":"a","expires_in":3599,"token_type":"Bearer"}"#).unwrap();
        assert_eq!(t.expires_in, Some(3599));
        assert!(t.refresh_token.is_none());
        assert!(t.scope.is_none());
        let t: TokenResponse =
            serde_json::from_str(r#"{"access_token":"a","scope":"openid https://www.googleapis.com/auth/drive.file"}"#).unwrap();
        assert_eq!(t.scope.as_deref(), Some("openid https://www.googleapis.com/auth/drive.file"));
    }

    #[test]
    fn scopes_keep_read_only_and_add_narrow_writes() {
        assert!(SCOPES.contains(&"https://www.googleapis.com/auth/calendar.readonly"));
        assert!(SCOPES.contains(&"https://www.googleapis.com/auth/gmail.readonly"));
        assert!(SCOPES.contains(&"https://www.googleapis.com/auth/calendar.app.created"));
        assert!(SCOPES.contains(&"https://www.googleapis.com/auth/drive.file"));
        assert!(!SCOPES.iter().any(|s| s.ends_with("/auth/calendar") || s.ends_with("/auth/drive")));
    }
}
