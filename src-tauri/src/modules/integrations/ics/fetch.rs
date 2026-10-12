//! Download one iCal feed: its own client (30 s total, 10 s connect, at most
//! five https-only redirects), a size cap, and errors that never contain the
//! secret address. The body is judged by its first line, not its
//! content-type: Apps Script web apps (`script.google.com/macros/s/…/exec`)
//! redirect to `script.googleusercontent.com` and may answer `text/plain`.

use std::sync::LazyLock;
use std::time::Duration;

use reqwest::redirect::{Attempt, Policy};
use reqwest::{Client, Url};

use crate::core::error::{AppError, AppResult};
use crate::core::http;

/// A school timetable for a year is well under this; anything bigger is not
/// a calendar we want in memory.
pub const MAX_BYTES: usize = 16 * 1024 * 1024;
const SERVICE: &str = "The calendar link";
pub const MAX_REDIRECTS: usize = 5;
const USER_AGENT: &str = concat!("Dossier/", env!("CARGO_PKG_VERSION"), " (personal desktop app)");

/// Whether to follow a redirect to `next` after `hops` earlier ones. Only
/// https, never this computer, and not forever.
pub fn redirect_allowed(next: &Url, hops: usize) -> Result<(), &'static str> {
    if hops >= MAX_REDIRECTS {
        return Err("too many redirects");
    }
    if next.scheme() != "https" {
        return Err("redirected to a non-https address");
    }
    let host = next.host_str().unwrap_or_default().to_ascii_lowercase();
    if host.is_empty() || host == "localhost" || host.ends_with(".localhost") {
        return Err("redirected to this computer");
    }
    Ok(())
}

fn policy(attempt: Attempt) -> reqwest::redirect::Action {
    // `previous` starts with the original address, so redirects so far are one fewer.
    match redirect_allowed(attempt.url(), attempt.previous().len().saturating_sub(1)) {
        Ok(()) => attempt.follow(),
        Err(why) => attempt.error(why),
    }
}

static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .timeout(Duration::from_secs(30))
        .connect_timeout(Duration::from_secs(10))
        .gzip(true)
        .user_agent(USER_AGENT)
        .redirect(Policy::custom(policy))
        .build()
        .unwrap_or_else(|e| {
            log::warn!("ics: could not build the feed client ({e}); redirects are off");
            Client::builder().redirect(Policy::none()).build().unwrap_or_default()
        })
});

/// GET the feed and return its text, or a readable error.
pub async fn fetch_text(url: &Url) -> AppResult<String> {
    let req = CLIENT.get(url.clone()).header("Accept", "text/calendar, */*;q=0.5");
    let mut res = http::send(SERVICE, req).await?;
    if res.content_length().is_some_and(|n| n > MAX_BYTES as u64) {
        return Err(too_big());
    }
    let mut body: Vec<u8> = Vec::new();
    loop {
        // Map by hand: reqwest's own error text includes the URL.
        let chunk = res
            .chunk()
            .await
            .map_err(|e| AppError::External(format!("{SERVICE} stopped answering part-way ({}).", kind(&e))))?;
        let Some(chunk) = chunk else { break };
        if body.len() + chunk.len() > MAX_BYTES {
            return Err(too_big());
        }
        body.extend_from_slice(&chunk);
    }
    // Unfold before decoding so a fold inside a UTF-8 character survives.
    let text = super::parse::decode(&body);
    if !super::map::looks_like_ics(&text) {
        return Err(AppError::External(
            "That link did not return a calendar. Copy the secret address in iCal format from the calendar's settings.".into(),
        ));
    }
    Ok(text)
}

fn too_big() -> AppError {
    AppError::External("That calendar is larger than 16 MB, so Dossier did not load it.".into())
}

fn kind(e: &reqwest::Error) -> &'static str {
    if e.is_timeout() {
        "timed out"
    } else if e.is_body() || e.is_decode() {
        "bad body"
    } else {
        "connection error"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn apps_script_redirects_are_followed_over_https_only() {
        let echo = u("https://script.googleusercontent.com/macros/echo?user_content_key=abc&lib=xyz");
        assert!(redirect_allowed(&echo, 0).is_ok());
        assert!(redirect_allowed(&echo, MAX_REDIRECTS - 1).is_ok());
        assert!(redirect_allowed(&echo, MAX_REDIRECTS).is_err());
        assert!(redirect_allowed(&u("http://script.googleusercontent.com/macros/echo"), 0).is_err());
        assert!(redirect_allowed(&u("https://localhost/x.ics"), 0).is_err());
        // The exec address itself passes validation.
        let exec = super::super::url::normalise_url("https://script.google.com/macros/s/AKfycbx123/exec").unwrap();
        assert_eq!(super::super::url::display_host(&exec), "script.google.com");
    }
}
