//! Gmail v1: list recent unread mail and read metadata + snippet only; that
//! is all the sync stores. Bodies are read in two places and never stored:
//! `fetch_text`, which the mail automations use to read a Sentry or Vercel
//! digest's body for project names, and `gmail_message::fetch_full`, which
//! the Mail page's reader calls on demand when the owner opens a message.
//! The headers fetched are the ones the folder classifier needs
//! (`mail::classify`); promotions and social mail are fetched too, so they can
//! be filed rather than silently dropped.

use chrono::{TimeZone, Utc};
use serde::Deserialize;

use crate::core::error::AppResult;
use crate::core::http;
use crate::core::text::{collapse_ws, html_unescape, strip_html, truncate_chars};
use crate::core::time::{fmt_utc, now_utc};
use crate::modules::integrations::mail::model::MailRow;

const LIST_URL: &str = "https://gmail.googleapis.com/gmail/v1/users/me/messages";
pub const QUERY: &str = "is:unread newer_than:3d";
const MAX_MESSAGES: &str = "100";
/// Message reads in flight at once (Gmail allows far more; this stays polite).
const CONCURRENCY: usize = 8;
/// `metadataHeaders` asked for on every message.
pub const HEADERS: [&str; 9] =
    ["From", "To", "Cc", "Subject", "Date", "List-Id", "List-Unsubscribe", "Precedence", "Auto-Submitted"];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MessageRef {
    id: String,
}

#[derive(Deserialize)]
struct ListResp {
    #[serde(default)]
    messages: Vec<MessageRef>,
}

#[derive(Deserialize)]
struct Header {
    name: String,
    value: String,
}

#[derive(Deserialize, Default)]
struct Payload {
    #[serde(default)]
    headers: Vec<Header>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Message {
    id: String,
    thread_id: String,
    #[serde(default)]
    label_ids: Vec<String>,
    #[serde(default)]
    snippet: String,
    #[serde(default)]
    internal_date: Option<String>,
    #[serde(default)]
    payload: Payload,
}

pub fn parse_list(body: &str) -> AppResult<Vec<String>> {
    let r: ListResp = serde_json::from_str(body)?;
    Ok(r.messages.into_iter().map(|m| m.id).collect())
}

/// Split `"Jane Doe" <jane@x.com>` / `jane@x.com` into (name, address).
pub fn parse_from(raw: &str) -> (String, String) {
    let raw = raw.trim();
    if let (Some(lt), Some(gt)) = (raw.rfind('<'), raw.rfind('>')) {
        if lt < gt {
            let addr = raw[lt + 1..gt].trim().to_lowercase();
            let name = raw[..lt].trim().trim_matches('"').trim().to_string();
            let name = if name.is_empty() { addr.split('@').next().unwrap_or_default().to_string() } else { name };
            return (name, addr);
        }
    }
    let addr = raw.to_lowercase();
    (addr.split('@').next().unwrap_or_default().to_string(), addr)
}

/// Every address in a To/Cc header, lowercased.
pub fn parse_addresses(raw: &str) -> Vec<String> {
    raw.split(',').map(|part| parse_from(part).1).filter(|a| a.contains('@')).collect()
}

/// `Precedence: bulk` / `list` / `junk`, or any `Auto-Submitted` but `no`.
pub fn is_bulk(precedence: Option<&str>, auto_submitted: Option<&str>) -> bool {
    let prec = precedence.map(|p| p.trim().to_ascii_lowercase());
    let auto = auto_submitted.map(|a| a.trim().to_ascii_lowercase());
    matches!(prec.as_deref(), Some("bulk" | "list" | "junk")) || auto.is_some_and(|a| !a.is_empty() && a != "no")
}

pub fn parse_message(body: &str, account: &str) -> AppResult<MailRow> {
    let m: Message = serde_json::from_str(body)?;
    let header = |n: &str| {
        m.payload
            .headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case(n))
            .map(|h| h.value.clone())
    };
    let (from_name, from_addr) = parse_from(&header("From").unwrap_or_default());
    let date = m
        .internal_date
        .as_deref()
        .and_then(|ms| ms.parse::<i64>().ok())
        .and_then(|ms| Utc.timestamp_millis_opt(ms).single())
        .map(fmt_utc)
        .unwrap_or_else(now_utc);
    let me = account.to_lowercase();
    let recipients = [header("To"), header("Cc")].into_iter().flatten().collect::<Vec<_>>().join(",");
    let to_me = parse_addresses(&recipients).iter().any(|a| *a == me);
    let list_id = header("List-Id").map(|v| truncate_chars(&collapse_ws(&v), 300)).filter(|v| !v.is_empty());
    Ok(MailRow {
        account: account.to_string(),
        thread_id: m.thread_id.clone(),
        from_name: truncate_chars(&from_name, 120),
        from_addr,
        subject: truncate_chars(&collapse_ws(&header("Subject").unwrap_or_else(|| "(no subject)".into())), 300),
        snippet: truncate_chars(&collapse_ws(&html_unescape(&m.snippet)), 400),
        date,
        is_newsletter: header("List-Unsubscribe").is_some(),
        labels: m.label_ids.clone(),
        list_id,
        to_me,
        bulk: is_bulk(header("Precedence").as_deref(), header("Auto-Submitted").as_deref()),
        folder: String::new(),
        folder_group: None,
        id: m.id,
    })
}

async fn fetch_message(token: &str, id: &str) -> AppResult<String> {
    let mut query: Vec<(&str, &str)> = vec![("format", "metadata")];
    query.extend(HEADERS.iter().map(|h| ("metadataHeaders", *h)));
    let req = http::API.get(format!("{LIST_URL}/{id}")).bearer_auth(token).query(&query);
    Ok(http::send("Gmail", req).await?.text().await?)
}

/// Recent unread messages (metadata only), newest first. A message that
/// fails to load is skipped with a warning rather than failing the sync.
pub async fn fetch_recent(token: &str, account: &str) -> AppResult<Vec<MailRow>> {
    let ids = list_ids(token, QUERY, MAX_MESSAGES).await?;
    fetch_rows(token, account, &ids).await
}

/// Message ids matching a Gmail search, newest first (`max` as a string, ≤ 500).
pub async fn list_ids(token: &str, query: &str, max: &str) -> AppResult<Vec<String>> {
    let list = http::API.get(LIST_URL).bearer_auth(token).query(&[("q", query), ("maxResults", max)]);
    parse_list(&http::send("Gmail", list).await?.text().await?)
}

/// Metadata and snippets for `ids`, newest first, a few reads at a time.
pub async fn fetch_rows(token: &str, account: &str, ids: &[String]) -> AppResult<Vec<MailRow>> {
    let mut rows = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(CONCURRENCY) {
        let mut set = tokio::task::JoinSet::new();
        for id in chunk {
            let (token, id) = (token.to_string(), id.clone());
            set.spawn(async move {
                let res = fetch_message(&token, &id).await;
                (id, res)
            });
        }
        while let Some(joined) = set.join_next().await {
            match joined {
                Ok((_, Ok(body))) => rows.push(parse_message(&body, account)?),
                Ok((id, Err(e))) => log::warn!("gmail message {id} skipped: {e}"),
                Err(e) => log::warn!("gmail message task failed: {e}"),
            }
        }
    }
    rows.sort_by(|a, b| b.date.cmp(&a.date));
    Ok(rows)
}

/// Body text cap for `fetch_text` (a Sentry weekly report is ~20 KB of text).
const MAX_TEXT_CHARS: usize = 60_000;

fn decode_part(data: &str) -> Option<String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(data.trim_end_matches('=')).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn collect_parts(part: &serde_json::Value, plain: &mut String, html: &mut String) {
    let mime = part.get("mimeType").and_then(|m| m.as_str()).unwrap_or("");
    if let Some(text) = part.pointer("/body/data").and_then(|d| d.as_str()).and_then(decode_part) {
        match mime {
            "text/plain" => plain.push_str(&text),
            "text/html" => html.push_str(&text),
            _ => {}
        }
    }
    for p in part.get("parts").and_then(|p| p.as_array()).into_iter().flatten() {
        collect_parts(p, plain, html);
    }
}

/// The readable text of a `format=full` message: its plain-text parts, else
/// its HTML stripped of tags and styles.
pub fn parse_text(body: &str) -> AppResult<String> {
    let v: serde_json::Value = serde_json::from_str(body)?;
    let (mut plain, mut html) = (String::new(), String::new());
    if let Some(payload) = v.get("payload") {
        collect_parts(payload, &mut plain, &mut html);
    }
    let text = if plain.trim().is_empty() { strip_html(&strip_blocks(&html)) } else { collapse_ws(&plain) };
    Ok(truncate_chars(&text, MAX_TEXT_CHARS))
}

/// Drop `<style>` and `<script>` contents, which `strip_html` would keep as text.
fn strip_blocks(html: &str) -> String {
    static BLOCKS: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?is)<(style|script)\b.*?</(style|script)\s*>").expect("blocks"));
    BLOCKS.replace_all(html, " ").into_owned()
}

/// One message's body text (see `parse_text`). Read-only; nothing is stored.
pub async fn fetch_text(token: &str, id: &str) -> AppResult<String> {
    let req = http::API.get(format!("{LIST_URL}/{id}")).bearer_auth(token).query(&[("format", "full")]);
    parse_text(&http::send("Gmail", req).await?.text().await?)
}

pub fn thread_link(account: &str, thread_id: &str) -> String {
    format!("https://mail.google.com/mail/u/{account}/#inbox/{thread_id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const MSG: &str = r#"{"id":"m1","threadId":"t1","labelIds":["UNREAD","INBOX","CATEGORY_UPDATES"],
      "snippet":"Hi Alex, can you review the doc by Friday? It&#39;s urgent",
      "internalDate":"1791280800000",
      "payload":{"headers":[{"name":"From","value":"\"Jane Doe\" <Jane@Example.com>"},
        {"name":"To","value":"\"Lee, Sam\" <sam@x.com>, Me <ME@x.com>"},
        {"name":"List-Id","value":"\"acme/web\" <web.acme.github.com>"},{"name":"Precedence","value":"list"},
        {"name":"Subject","value":"Doc   review"},{"name":"List-Unsubscribe","value":"<mailto:u@x.com>"}]}}"#;

    #[test]
    fn parses_list() {
        assert_eq!(parse_list(r#"{"messages":[{"id":"a","threadId":"t"}],"resultSizeEstimate":1}"#).unwrap(), vec!["a"]);
        assert!(parse_list(r#"{"resultSizeEstimate":0}"#).unwrap().is_empty());
    }

    #[test]
    fn parses_metadata_message() {
        let r = parse_message(MSG, "me@x.com").unwrap();
        assert_eq!(r.from_name, "Jane Doe");
        assert_eq!(r.from_addr, "jane@example.com");
        assert_eq!(r.subject, "Doc review");
        assert!(r.snippet.contains("It's urgent"));
        assert!(r.is_newsletter);
        assert_eq!(r.thread_id, "t1");
        assert_eq!(r.date, "2026-10-06T10:00:00Z");
        assert_eq!(r.labels.len(), 3);
        assert!(r.to_me, "the account is in To, matched case-insensitively");
        assert!(r.bulk);
        assert_eq!(r.list_id.as_deref(), Some("\"acme/web\" <web.acme.github.com>"));
        assert!(r.folder.is_empty());
        let other = parse_message(MSG, "you@x.com").unwrap();
        assert!(!other.to_me);
    }

    #[test]
    fn detects_bulk_headers() {
        assert!(is_bulk(Some("Bulk"), None));
        assert!(is_bulk(None, Some("auto-generated")));
        assert!(!is_bulk(None, Some("no")));
        assert!(!is_bulk(Some("first-class"), None));
        assert!(!is_bulk(None, None));
    }

    #[test]
    fn parses_address_lists() {
        assert_eq!(parse_addresses("a@x.com, \"B\" <b@y.com>"), vec!["a@x.com", "b@y.com"]);
        assert!(parse_addresses("undisclosed-recipients:;").is_empty());
    }

    #[test]
    fn parses_from_variants() {
        assert_eq!(parse_from("bob@x.com"), ("bob".into(), "bob@x.com".into()));
        assert_eq!(parse_from("<bob@x.com>"), ("bob".into(), "bob@x.com".into()));
        assert_eq!(parse_from("Bob B <bob@x.com>"), ("Bob B".into(), "bob@x.com".into()));
    }

    #[test]
    fn builds_thread_links() {
        assert_eq!(thread_link("me@x.com", "t1"), "https://mail.google.com/mail/u/me@x.com/#inbox/t1");
    }

    #[test]
    fn body_text_prefers_plain_parts_and_strips_html() {
        let html_only = r#"{"payload":{"mimeType":"multipart/alternative","parts":[{"mimeType":"text/html","body":{"data":"PGh0bWw-PHN0eWxlPi5he2NvbG9yOnJlZH08L3N0eWxlPjxwPlByb2plY3QgbmFtZTwvcD48dGQ-Zml0bmVzcy1pb3M8L3RkPjwvaHRtbD4="}}]}}"#;
        assert_eq!(parse_text(html_only).unwrap(), "Project name fitness-ios");
        let both = r#"{"payload":{"mimeType":"multipart/alternative","parts":[{"mimeType":"text/plain","body":{"data":"UGxhaW4gZml0bmVzcy13ZWINCjMyIGVycm9ycw=="}},{"mimeType":"text/html","body":{"data":"PGh0bWw-PHN0eWxlPi5he2NvbG9yOnJlZH08L3N0eWxlPjxwPlByb2plY3QgbmFtZTwvcD48dGQ-Zml0bmVzcy1pb3M8L3RkPjwvaHRtbD4="}}]}}"#;
        assert_eq!(parse_text(both).unwrap(), "Plain fitness-web 32 errors");
    }
}
