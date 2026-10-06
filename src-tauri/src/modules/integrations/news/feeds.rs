//! Fetch and parse news sources: RSS/Atom/JSON Feed via `feed-rs`, plus the
//! Hacker News Algolia search API (which carries points).

use chrono::{DateTime, Duration, Utc};
use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED};
use reqwest::StatusCode;
use feed_rs::model::LinkTarget;
use serde::{Deserialize, Serialize};

use super::aggregators;
use super::registry::FeedKind;
use crate::core::error::{AppError, AppResult};
use crate::core::http;
use crate::core::text::{collapse_ws, strip_html, truncate_chars};

/// Ignore anything older than this (arXiv and sparse blogs carry old entries).
const MAX_AGE_DAYS: i64 = 7;
const MAX_BYTES: usize = 5 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct NewsSource {
    pub id: String,
    pub name: String,
    pub url: String,
    pub kind: FeedKind,
    pub format: String,
    pub enabled: bool,
    pub builtin: bool,
    #[serde(skip)]
    pub etag: Option<String>,
    #[serde(skip)]
    pub last_modified: Option<String>,
    pub last_fetched: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RawItem {
    pub url: String,
    pub title: String,
    pub published: DateTime<Utc>,
    pub summary: Option<String>,
    pub points: Option<i64>,
    /// Aggregator discussion page (the HN thread) when `url` is the linked story.
    pub discussion_url: Option<String>,
}

pub enum Fetched {
    NotModified,
    Items { items: Vec<RawItem>, etag: Option<String>, last_modified: Option<String> },
}

fn recent(published: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    published > now - Duration::days(MAX_AGE_DAYS) && published < now + Duration::hours(6)
}

pub fn parse_feed(bytes: &[u8], now: DateTime<Utc>) -> AppResult<Vec<RawItem>> {
    let feed = feed_rs::parser::parse(bytes).map_err(|e| AppError::External(format!("feed could not be parsed: {e}")))?;
    let items = feed
        .entries
        .into_iter()
        .filter_map(|e| {
            let plain = || e.links.iter().filter(|l| l.target.is_none());
            let link = plain()
                .find(|l| l.rel.as_deref().is_none_or(|r| r == "alternate"))
                .or_else(|| plain().next())
                .map(|l| l.href.clone())
                .or_else(|| e.id.starts_with("http").then(|| e.id.clone()))?;
            let comments = e.links.iter().find(|l| l.target == Some(LinkTarget::Comments)).map(|l| l.href.as_str());
            let title = collapse_ws(&strip_html(&e.title.as_ref()?.content));
            if title.is_empty() {
                return None;
            }
            let published = e.published.or(e.updated)?;
            let raw = e
                .summary
                .as_ref()
                .map(|s| s.content.clone())
                .or_else(|| e.content.as_ref().and_then(|c| c.body.clone()));
            let r = aggregators::resolve(&link, &e.id, comments, raw.as_deref(), &title);
            let summary = raw.map(|s| truncate_chars(&strip_html(&s), 600)).filter(|s| !s.is_empty());
            Some(RawItem {
                url: r.url,
                title: truncate_chars(&r.title, 300),
                published,
                summary,
                points: None,
                discussion_url: r.discussion_url,
            })
        })
        .filter(|i| recent(i.published, now))
        .collect();
    Ok(items)
}

/// Keep only AI stories from feeds that cover all of tech.
pub fn topic_filter(source_id: &str, items: Vec<RawItem>) -> Vec<RawItem> {
    if !aggregators::AI_FILTERED_SOURCES.contains(&source_id) {
        return items;
    }
    items
        .into_iter()
        .filter(|i| aggregators::looks_ai(&format!("{} {}", i.title, i.summary.as_deref().unwrap_or(""))))
        .collect()
}

#[derive(Deserialize)]
struct HnResp {
    #[serde(default)]
    hits: Vec<HnHit>,
}

#[derive(Deserialize)]
struct HnHit {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    points: Option<i64>,
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default, rename = "objectID")]
    object_id: String,
}

/// The HN thread for an Algolia `objectID` (digits only, so it is safe to embed).
pub fn hn_item_url(object_id: &str) -> Option<String> {
    let id = object_id.trim();
    (!id.is_empty() && id.len() <= 20 && id.chars().all(|c| c.is_ascii_digit()))
        .then(|| format!("https://news.ycombinator.com/item?id={id}"))
}

pub fn parse_hn(bytes: &[u8], now: DateTime<Utc>) -> AppResult<Vec<RawItem>> {
    let r: HnResp = serde_json::from_slice(bytes)?;
    Ok(r.hits
        .into_iter()
        .filter_map(|h| {
            let published = DateTime::parse_from_rfc3339(h.created_at.as_deref()?).ok()?.with_timezone(&Utc);
            let discussion = hn_item_url(&h.object_id)?;
            // The linked article is the story; the HN thread is only discussion.
            let url = h.url.filter(|u| !u.trim().is_empty()).unwrap_or_else(|| discussion.clone());
            Some(RawItem {
                url,
                title: truncate_chars(&h.title?, 300),
                published,
                summary: None,
                points: h.points,
                discussion_url: Some(discussion),
            })
        })
        .filter(|i| recent(i.published, now))
        .collect())
}

fn header_str(h: &reqwest::header::HeaderMap, name: reqwest::header::HeaderName) -> Option<String> {
    h.get(name).and_then(|v| v.to_str().ok()).map(str::to_string)
}

/// Conditional GET (ETag / Last-Modified), gzip, 15 s timeout.
pub async fn fetch(src: &NewsSource) -> AppResult<Fetched> {
    let mut req = http::FEEDS.get(&src.url);
    if let Some(e) = &src.etag {
        req = req.header(IF_NONE_MATCH, e);
    }
    if let Some(m) = &src.last_modified {
        req = req.header(IF_MODIFIED_SINCE, m);
    }
    let res = http::send(&src.name, req).await?;
    if res.status() == StatusCode::NOT_MODIFIED {
        return Ok(Fetched::NotModified);
    }
    let etag = header_str(res.headers(), ETAG);
    let last_modified = header_str(res.headers(), LAST_MODIFIED);
    let bytes = res.bytes().await?;
    if bytes.len() > MAX_BYTES {
        return Err(AppError::External(format!("{} sent more than 5 MB", src.name)));
    }
    let now = Utc::now();
    let items = if src.format == "hn" { parse_hn(&bytes, now)? } else { topic_filter(&src.id, parse_feed(&bytes, now)?) };
    Ok(Fetched::Items { items, etag, last_modified })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-10-06T12:00:00Z").unwrap().with_timezone(&Utc)
    }

    const RSS: &str = r#"<?xml version="1.0"?><rss version="2.0"><channel><title>T</title><link>https://t.co</link>
      <item><title>Lab ships &lt;b&gt;model&lt;/b&gt;</title><link>https://lab.ai/news/model?utm_source=rss</link>
        <description>&lt;p&gt;A new model.&lt;/p&gt;</description><pubDate>Mon, 05 Oct 2026 16:00:00 GMT</pubDate></item>
      <item><title>Old post</title><link>https://lab.ai/old</link><pubDate>Mon, 01 Jan 2024 00:00:00 GMT</pubDate></item>
      <item><title>No date</title><link>https://lab.ai/nodate</link></item>
    </channel></rss>"#;

    const ATOM: &str = r#"<?xml version="1.0" encoding="utf-8"?><feed xmlns="http://www.w3.org/2005/Atom"><title>S</title>
      <id>urn:x</id><updated>2026-10-06T08:00:00Z</updated>
      <entry><title>Atom entry</title><link href="https://simon.net/2026/Oct/6/x/" rel="alternate"/>
        <id>urn:e1</id><updated>2026-10-06T08:00:00Z</updated><summary>Short</summary></entry></feed>"#;

    #[test]
    fn parses_rss_and_drops_old_or_undated() {
        let items = parse_feed(RSS.as_bytes(), now()).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Lab ships model");
        assert_eq!(items[0].url, "https://lab.ai/news/model?utm_source=rss");
        assert_eq!(items[0].summary.as_deref(), Some("A new model."));
    }

    #[test]
    fn parses_atom() {
        let items = parse_feed(ATOM.as_bytes(), now()).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].url, "https://simon.net/2026/Oct/6/x/");
        assert_eq!(items[0].summary.as_deref(), Some("Short"));
    }

    #[test]
    fn parses_hn_hits() {
        let body = r#"{"hits":[
          {"title":"Show HN: thing","url":"https://thing.dev","points":250,"created_at":"2026-10-06T09:00:00Z","objectID":"1"},
          {"title":"Ask HN: AI?","url":null,"points":120,"created_at":"2026-10-06T10:00:00.000Z","objectID":"2"}
        ]}"#;
        let items = parse_hn(body.as_bytes(), now()).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].points, Some(250));
        assert_eq!(items[0].url, "https://thing.dev", "the linked article is the story");
        assert_eq!(items[0].discussion_url.as_deref(), Some("https://news.ycombinator.com/item?id=1"));
        assert_eq!(items[1].url, "https://news.ycombinator.com/item?id=2");
        assert_eq!(items[1].discussion_url.as_deref(), Some("https://news.ycombinator.com/item?id=2"));
    }

    #[test]
    fn hn_item_urls_only_accept_numeric_ids() {
        assert_eq!(hn_item_url("123").as_deref(), Some("https://news.ycombinator.com/item?id=123"));
        assert!(hn_item_url("").is_none());
        assert!(hn_item_url("1&x=2").is_none());
    }

    #[test]
    fn rss_comments_are_not_the_story_link() {
        let rss = r#"<?xml version="1.0"?><rss version="2.0"><channel><title>Lobsters</title><link>https://lobste.rs/</link>
          <item><title>Timestral</title><comments>https://lobste.rs/s/7r9dcc/timestral</comments>
            <link>https://mistral.ai/news/timestral/</link><guid>https://lobste.rs/s/7r9dcc</guid>
            <pubDate>Mon, 05 Oct 2026 16:00:00 GMT</pubDate></item></channel></rss>"#;
        let items = parse_feed(rss.as_bytes(), now()).unwrap();
        assert_eq!(items[0].url, "https://mistral.ai/news/timestral/");
        assert_eq!(items[0].discussion_url.as_deref(), Some("https://lobste.rs/s/7r9dcc/timestral"));
    }

    #[test]
    fn general_feeds_keep_only_ai_items() {
        let mk = |t: &str| RawItem {
            url: "https://x.com/a".into(),
            title: t.into(),
            published: now(),
            summary: None,
            points: None,
            discussion_url: None,
        };
        let items = vec![mk("OpenAI raises money"), mk("Vinted listings surge")];
        assert_eq!(topic_filter("techmeme", items.clone()).len(), 1);
        assert_eq!(topic_filter("verge", items).len(), 2);
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_feed(b"not xml", now()).is_err());
    }
}
