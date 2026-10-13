//! Fetch the linked article for briefing stories whose feed excerpt is thin
//! (an HN link carries only a title), extract its text and cache it per URL.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, LazyLock};
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, Utc};
use reqwest::header::CONTENT_TYPE;
use reqwest::{redirect, Client, Url};
use rusqlite::{params, Connection, OptionalExtension};

use super::cluster::normalize_url;
use super::extract::{extract_text, is_thin};
use super::registry::SourceKind;
use super::store::{primary_source, NewsStory};
use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::time::fmt_utc;

const MAX_PAGE_BYTES: usize = 2 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;
pub const MAX_CONCURRENT: usize = 3;
/// A failed fetch is retried after this long; a successful one is kept.
const RETRY_FAILED_HOURS: i64 = 6;
const KEEP_DAYS: i64 = 30;
const USER_AGENT: &str = concat!("Mozilla/5.0 (compatible; Dossier/", env!("CARGO_PKG_VERSION"), "; personal news reader)");

static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    let policy = redirect::Policy::custom(|attempt| {
        if attempt.previous().len() > MAX_REDIRECTS {
            attempt.error("too many redirects")
        } else if !is_public_http_url(attempt.url()) {
            attempt.stop()
        } else {
            attempt.follow()
        }
    });
    Client::builder()
        .timeout(StdDuration::from_secs(10))
        .connect_timeout(StdDuration::from_secs(5))
        .gzip(true)
        .redirect(policy)
        .user_agent(USER_AGENT)
        .build()
        .unwrap_or_else(|_| Client::new())
});

/// Only http(s) to a named or public host: feeds must not make Dossier fetch
/// localhost or a private-network address.
pub fn is_public_http_url(url: &Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = url.host_str() else { return false };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.eq_ignore_ascii_case("localhost") || host.ends_with(".localhost") || host.ends_with(".local") {
        return false;
    }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => !(ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_unspecified()),
        Ok(IpAddr::V6(ip)) => !(ip.is_loopback() || ip.is_unspecified() || (ip.segments()[0] & 0xfe00) == 0xfc00),
        Err(_) => true,
    }
}

/// HTML only: PDFs, images and other binaries are skipped.
pub fn is_html(content_type: Option<&str>) -> bool {
    let ct = content_type.unwrap_or("").to_ascii_lowercase();
    ct.starts_with("text/html") || ct.starts_with("application/xhtml+xml")
}

/// The URL to read for a story, when its excerpt is thin and the best source
/// is an actual article rather than an aggregator thread.
pub fn article_target(story: &NewsStory) -> Option<String> {
    if !is_thin(story.summary.as_deref()) {
        return None;
    }
    let best = primary_source(&story.sources)?;
    if best.source_kind == SourceKind::Aggregator || best.url.to_ascii_lowercase().ends_with(".pdf") {
        return None;
    }
    normalize_url(&best.url)
}

async fn fetch_html(url: &str) -> AppResult<String> {
    let parsed = Url::parse(url).map_err(|_| AppError::invalid("not a URL"))?;
    if !is_public_http_url(&parsed) {
        return Err(AppError::External("only public http(s) pages are fetched".into()));
    }
    let mut res = CLIENT
        .get(parsed)
        .send()
        .await
        .map_err(|e| AppError::External(format!("unreachable: {}", e.without_url())))?;
    if !res.status().is_success() {
        return Err(AppError::External(format!("HTTP {}", res.status().as_u16())));
    }
    let ct = res.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok()).map(str::to_string);
    if !is_html(ct.as_deref()) {
        return Err(AppError::External(format!("not an HTML page ({})", ct.unwrap_or_else(|| "no type".into()))));
    }
    if res.content_length().is_some_and(|n| n > MAX_PAGE_BYTES as u64) {
        return Err(AppError::External("page is larger than 2 MB".into()));
    }
    let mut body: Vec<u8> = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|e| AppError::External(e.without_url().to_string()))? {
        if body.len() + chunk.len() > MAX_PAGE_BYTES {
            return Err(AppError::External("page is larger than 2 MB".into()));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// Fetch and extract one article. `Ok(None)` means the page had no article text.
pub async fn fetch_article_text(url: &str) -> AppResult<Option<String>> {
    let html = fetch_html(url).await?;
    Ok(extract_text(&html, Some(url)))
}

/// Cached text for `url`: `Some(Some(text))` hit, `Some(None)` recent failure,
/// `None` when it should be fetched.
pub fn cached(c: &Connection, url: &str, now: DateTime<Utc>) -> AppResult<Option<Option<String>>> {
    let row: Option<(Option<String>, String)> = c
        .query_row(
            "SELECT text, fetched_at FROM integrations_news_articles WHERE url = ?1",
            [url],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(row.and_then(|(text, at)| match text {
        Some(t) => Some(Some(t)),
        None => {
            let fresh = DateTime::parse_from_rfc3339(&at)
                .map(|t| now - t.with_timezone(&Utc) < Duration::hours(RETRY_FAILED_HOURS))
                .unwrap_or(false);
            fresh.then_some(None)
        }
    }))
}

pub fn save(c: &Connection, url: &str, text: Option<&str>, error: Option<&str>, now: DateTime<Utc>) -> AppResult<()> {
    c.execute(
        "INSERT INTO integrations_news_articles(url, text, error, fetched_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(url) DO UPDATE SET text = excluded.text, error = excluded.error, fetched_at = excluded.fetched_at",
        params![url, text, error, fmt_utc(now)],
    )?;
    c.execute(
        "DELETE FROM integrations_news_articles WHERE fetched_at < ?1",
        [fmt_utc(now - Duration::days(KEEP_DAYS))],
    )?;
    Ok(())
}

/// Article text per cluster id for the given (briefing) stories, fetching at
/// most [`MAX_CONCURRENT`] pages at a time. Failures are logged and cached;
/// they never fail the briefing.
pub async fn texts_for(db: &Db, stories: &[NewsStory]) -> HashMap<String, (String, String)> {
    let targets: Vec<(String, String)> =
        stories.iter().filter_map(|s| article_target(s).map(|u| (s.cluster_id.clone(), u))).collect();
    let texts = texts_for_urls(db, targets.iter().map(|(_, u)| u.clone()).collect()).await;
    targets
        .into_iter()
        .filter_map(|(id, url)| texts.get(&url).map(|t| (id, (url.clone(), t.clone()))))
        .collect()
}

/// Text per (normalised) URL, from the cache or fetched [`MAX_CONCURRENT`] at
/// a time. URLs with no text (failed, not HTML, nothing article-like) are
/// absent; failures are cached so they are not retried for a while.
pub async fn texts_for_urls(db: &Db, urls: Vec<String>) -> HashMap<String, String> {
    let mut urls = urls;
    urls.sort();
    urls.dedup();
    if urls.is_empty() {
        return HashMap::new();
    }
    let now = Utc::now();
    let lookup = urls.clone();
    let hits = db
        .call(move |c| {
            lookup
                .into_iter()
                .map(|url| Ok((url.clone(), cached(c, &url, now)?)))
                .collect::<AppResult<Vec<_>>>()
        })
        .await
        .unwrap_or_else(|e| {
            log::warn!("news article cache read failed: {e}");
            urls.into_iter().map(|url| (url, None)).collect()
        });
    let mut out = HashMap::new();
    let mut set = tokio::task::JoinSet::new();
    let gate = Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT));
    for (url, hit) in hits {
        match hit {
            Some(Some(text)) => {
                out.insert(url, text);
            }
            Some(None) => {}
            None => {
                let gate = gate.clone();
                set.spawn(async move {
                    let _permit = gate.acquire_owned().await;
                    let res = fetch_article_text(&url).await;
                    (url, res)
                });
            }
        }
    }
    let mut fetched = Vec::new();
    while let Some(joined) = set.join_next().await {
        let Ok((url, res)) = joined else { continue };
        let (text, error) = match res {
            Ok(Some(t)) => (Some(t), None),
            Ok(None) => (None, Some("no article text found".to_string())),
            Err(e) => {
                log::warn!("news article fetch failed for {url}: {e}");
                (None, Some(e.to_string()))
            }
        };
        if let Some(t) = &text {
            out.insert(url.clone(), t.clone());
        }
        fetched.push((url, text, error));
    }
    if !fetched.is_empty() {
        let saved = db
            .call(move |c| {
                for (url, text, error) in &fetched {
                    save(c, url, text.as_deref(), error.as_deref(), now)?;
                }
                Ok(())
            })
            .await;
        if let Err(e) = saved {
            log::warn!("news article cache write failed: {e}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::integrations::news::stories::StorySource;
    

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn only_public_http_hosts() {
        assert!(is_public_http_url(&url("https://ai.meta.com/blog/x")));
        assert!(is_public_http_url(&url("http://93.184.216.34/")));
        assert!(!is_public_http_url(&url("file:///etc/passwd")));
        assert!(!is_public_http_url(&url("http://localhost:8080/")));
        assert!(!is_public_http_url(&url("http://127.0.0.1/")));
        assert!(!is_public_http_url(&url("http://192.168.1.10/")));
        assert!(!is_public_http_url(&url("http://[::1]/")));
    }

    #[test]
    fn html_content_types_only() {
        assert!(is_html(Some("text/html; charset=utf-8")));
        assert!(is_html(Some("application/xhtml+xml")));
        assert!(!is_html(Some("application/pdf")));
        assert!(!is_html(Some("image/png")));
        assert!(!is_html(None));
    }

    fn source(url: &str, kind: SourceKind) -> StorySource {
        StorySource {
            source_id: "hn".into(),
            name: "Hacker News".into(),
            kind: crate::modules::integrations::news::registry::FeedKind::Aggregator,
            url: url.into(),
            title: "Muse Wonder".into(),
            org: "Meta".into(),
            source_kind: kind,
            note: None,
            discussion_url: Some("https://news.ycombinator.com/item?id=9".into()),
            points: Some(412),
        }
    }

    fn story(summary: Option<&str>, sources: Vec<StorySource>) -> NewsStory {
        NewsStory {
            cluster_id: "c".into(),
            title: "Muse Wonder".into(),
            url: sources[0].url.clone(),
            summary: summary.map(str::to_string),
            published: "2026-10-12T10:00:00Z".into(),
            points: Some(412),
            source_count: 1,
            sources,
        }
    }

    #[test]
    fn targets_thin_stories_at_their_primary_article() {
        let hn = story(None, vec![source("https://ai.meta.com/blog/muse-wonder/", SourceKind::OfficialLab)]);
        assert_eq!(article_target(&hn).as_deref(), Some("https://ai.meta.com/blog/muse-wonder"));
        let rich = story(Some(&"word ".repeat(80)), vec![source("https://ai.meta.com/blog/x", SourceKind::OfficialLab)]);
        assert_eq!(article_target(&rich), None);
        let ask = story(None, vec![source("https://news.ycombinator.com/item?id=9", SourceKind::Aggregator)]);
        assert_eq!(article_target(&ask), None);
        let pdf = story(None, vec![source("https://arxiv.org/pdf/2610.01234.pdf", SourceKind::ResearchVenue)]);
        assert_eq!(article_target(&pdf), None);
    }

    #[test]
    fn cache_hits_and_retries_failures_later() {
        let db = crate::modules::test_db();
        db.with(|c| {
            let now = Utc::now();
            assert_eq!(cached(c, "https://a.com/x", now)?, None);
            save(c, "https://a.com/x", Some("Body text"), None, now)?;
            assert_eq!(cached(c, "https://a.com/x", now)?, Some(Some("Body text".into())));
            save(c, "https://a.com/bad", None, Some("HTTP 404"), now)?;
            assert_eq!(cached(c, "https://a.com/bad", now)?, Some(None));
            assert_eq!(cached(c, "https://a.com/bad", now + Duration::hours(RETRY_FAILED_HOURS + 1))?, None);
            Ok(())
        })
        .unwrap();
    }
}
