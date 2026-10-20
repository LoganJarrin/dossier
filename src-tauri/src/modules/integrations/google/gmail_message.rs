//! Gmail v1: one message in full (`format=full`) for the Mail page's reader.
//! The body is fetched on demand each time the owner opens a message and is
//! handed straight to the UI; it is never written to SQLite or disk. The
//! scope is gmail.readonly, so opening a message does not mark it read.

use chrono::{DateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};

use super::gmail::{parse_from, thread_link};
use crate::core::error::AppResult;
use crate::core::http;
use crate::core::text::{collapse_ws, truncate_chars};
use crate::core::time::{fmt_utc, now_utc};

const MESSAGE_URL: &str = "https://gmail.googleapis.com/gmail/v1/users/me/messages";
/// Cap per body kind (HTML, text). Larger mail is cut and flagged `truncated`.
const MAX_BODY_BYTES: usize = 2_000_000;
const MAX_ATTACHMENTS: usize = 100;
const MAX_RECIPIENTS: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Address {
    pub name: String,
    pub address: String,
}

/// An attachment as listed; its bytes are not downloaded.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub filename: String,
    pub mime_type: String,
    pub size: u64,
    pub attachment_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FullMessage {
    pub id: String,
    pub thread_id: String,
    pub account: String,
    /// The thread in Gmail on the web.
    pub link: String,
    pub from_name: String,
    pub from_addr: String,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    /// RFC 3339, UTC.
    pub date: String,
    pub subject: String,
    /// The text/html parts, decoded. Untrusted: the UI renders it sandboxed.
    pub html: Option<String>,
    /// The text/plain parts, decoded.
    pub text: Option<String>,
    pub attachments: Vec<Attachment>,
    /// A body was longer than the cap and was cut.
    pub truncated: bool,
}

#[derive(Deserialize, Default)]
struct Header {
    name: String,
    value: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Body {
    #[serde(default)]
    size: u64,
    #[serde(default)]
    data: Option<String>,
    #[serde(default)]
    attachment_id: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Part {
    #[serde(default)]
    mime_type: String,
    #[serde(default)]
    filename: String,
    #[serde(default)]
    headers: Vec<Header>,
    #[serde(default)]
    body: Body,
    #[serde(default)]
    parts: Vec<Part>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawMessage {
    id: String,
    thread_id: String,
    #[serde(default)]
    internal_date: Option<String>,
    #[serde(default)]
    payload: Part,
}

#[derive(Default)]
struct Collected {
    html: String,
    text: String,
    attachments: Vec<Attachment>,
    truncated: bool,
}

fn header<'a>(headers: &'a [Header], name: &str) -> Option<&'a str> {
    headers.iter().find(|h| h.name.eq_ignore_ascii_case(name)).map(|h| h.value.as_str())
}

/// The `charset` parameter of a part's Content-Type, if any.
fn charset(part: &Part) -> Option<String> {
    let content_type = header(&part.headers, "Content-Type")?;
    content_type.split(';').skip(1).find_map(|param| {
        let (key, value) = param.split_once('=')?;
        key.trim().eq_ignore_ascii_case("charset").then(|| value.trim().trim_matches('"').to_string())
    })
}

/// Gmail's base64url body data (padding optional).
fn decode_data(data: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(data.trim_end_matches('=')).ok()
}

/// Bytes in the part's charset; unknown or missing charsets read as UTF-8.
/// Invalid sequences become U+FFFD rather than failing.
pub fn decode_text(bytes: &[u8], charset: Option<&str>) -> String {
    let encoding = charset
        .and_then(|c| encoding_rs::Encoding::for_label(c.trim().as_bytes()))
        .unwrap_or(encoding_rs::UTF_8);
    let (text, _, _) = encoding.decode(bytes);
    text.into_owned()
}

fn append(target: &mut String, text: &str, truncated: &mut bool) {
    if !target.is_empty() && target.len() < MAX_BODY_BYTES {
        target.push('\n');
    }
    let room = MAX_BODY_BYTES.saturating_sub(target.len());
    if text.len() <= room {
        target.push_str(text);
        return;
    }
    *truncated = true;
    let mut cut = room;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    target.push_str(&text[..cut]);
}

/// Walk the MIME tree: named parts are attachments, text/html and
/// text/plain parts are the body (concatenated in order when split).
fn walk(part: &Part, out: &mut Collected) {
    let mime = part.mime_type.to_ascii_lowercase();
    if !part.filename.is_empty() {
        if out.attachments.len() < MAX_ATTACHMENTS {
            out.attachments.push(Attachment {
                filename: truncate_chars(&part.filename, 200),
                mime_type: part.mime_type.clone(),
                size: part.body.size,
                attachment_id: part.body.attachment_id.clone(),
            });
        }
        return;
    }
    let is_html = mime == "text/html";
    if is_html || mime == "text/plain" {
        if let Some(bytes) = part.body.data.as_deref().and_then(decode_data) {
            let text = decode_text(&bytes, charset(part).as_deref());
            let target = if is_html { &mut out.html } else { &mut out.text };
            append(target, &text, &mut out.truncated);
        }
    }
    for child in &part.parts {
        walk(child, out);
    }
}

/// Split an address header on commas outside quotes and angle brackets, so
/// `"Lee, Sam" <sam@x.com>` stays one address.
pub fn split_addresses(raw: &str) -> Vec<Address> {
    let mut pieces = Vec::new();
    let mut current = String::new();
    let (mut quoted, mut angled) = (false, false);
    for ch in raw.chars() {
        match ch {
            '"' => quoted = !quoted,
            '<' if !quoted => angled = true,
            '>' if !quoted => angled = false,
            ',' if !quoted && !angled => {
                pieces.push(std::mem::take(&mut current));
                continue;
            }
            _ => {}
        }
        current.push(ch);
    }
    pieces.push(current);
    pieces
        .iter()
        .map(|p| p.trim())
        .filter(|p| p.contains('@'))
        .take(MAX_RECIPIENTS)
        .map(|p| {
            let (name, address) = parse_from(p);
            Address { name: truncate_chars(&name, 120), address }
        })
        .collect()
}

fn message_date(internal_ms: Option<&str>, date_header: Option<&str>) -> String {
    internal_ms
        .and_then(|ms| ms.parse::<i64>().ok())
        .and_then(|ms| Utc.timestamp_millis_opt(ms).single())
        .or_else(|| {
            date_header
                .and_then(|d| DateTime::parse_from_rfc2822(d.trim()).ok())
                .map(|d| d.with_timezone(&Utc))
        })
        .map(fmt_utc)
        .unwrap_or_else(now_utc)
}

/// A `format=full` message for the reader.
pub fn parse_full(body: &str, account: &str) -> AppResult<FullMessage> {
    let m: RawMessage = serde_json::from_str(body)?;
    let headers = &m.payload.headers;
    let (from_name, from_addr) = parse_from(header(headers, "From").unwrap_or_default());
    let subject = collapse_ws(header(headers, "Subject").unwrap_or_default());
    let mut out = Collected::default();
    walk(&m.payload, &mut out);
    Ok(FullMessage {
        link: thread_link(account, &m.thread_id),
        account: account.to_string(),
        from_name: truncate_chars(&from_name, 120),
        from_addr,
        to: split_addresses(header(headers, "To").unwrap_or_default()),
        cc: split_addresses(header(headers, "Cc").unwrap_or_default()),
        date: message_date(m.internal_date.as_deref(), header(headers, "Date")),
        subject: if subject.is_empty() { "(no subject)".into() } else { truncate_chars(&subject, 1000) },
        html: Some(out.html).filter(|h| !h.trim().is_empty()),
        text: Some(out.text).filter(|t| !t.trim().is_empty()),
        attachments: out.attachments,
        truncated: out.truncated,
        id: m.id,
        thread_id: m.thread_id,
    })
}

/// Fetch one message in full. Read-only; nothing is stored.
pub async fn fetch_full(token: &str, account: &str, id: &str) -> AppResult<FullMessage> {
    let req = http::API.get(format!("{MESSAGE_URL}/{id}")).bearer_auth(token).query(&[("format", "full")]);
    parse_full(&http::send("Gmail", req).await?.text().await?, account)
}

#[cfg(test)]
#[path = "gmail_message_tests.rs"]
mod tests;
