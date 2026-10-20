//! Top-level comments of a Hacker News thread (Algolia items API), for
//! on-demand research. Comments are community opinion, never facts.

use reqwest::Url;
use serde::{Deserialize, Serialize};

use crate::core::error::{AppError, AppResult};
use crate::core::http;
use crate::core::text::{strip_html, truncate_chars};

pub const MAX_COMMENTS: usize = 15;
pub const MAX_TOTAL_CHARS: usize = 4000;
const MAX_COMMENT_CHARS: usize = 600;
const MIN_COMMENT_CHARS: usize = 40;
/// Large threads can be several MB of JSON.
const MAX_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    pub author: String,
    pub text: String,
    /// Replies beneath this comment: a rough measure of how much it was discussed.
    pub replies: usize,
}

#[derive(Deserialize)]
struct Item {
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    children: Vec<Item>,
}

/// The numeric id of an HN thread URL (`news.ycombinator.com/item?id=N`).
pub fn thread_id(url: &str) -> Option<String> {
    let u = Url::parse(url.trim()).ok()?;
    let host = u.host_str()?.to_lowercase();
    if host != "news.ycombinator.com" || u.path() != "/item" {
        return None;
    }
    let id = u.query_pairs().find(|(k, _)| k == "id").map(|(_, v)| v.into_owned())?;
    (!id.is_empty() && id.len() <= 20 && id.chars().all(|c| c.is_ascii_digit())).then_some(id)
}

fn descendants(item: &Item) -> usize {
    item.children.iter().map(|c| 1 + descendants(c)).sum()
}

/// The most-discussed top-level comments as plain text, within
/// [`MAX_COMMENTS`] and [`MAX_TOTAL_CHARS`]. Deleted and one-line comments are skipped.
pub fn parse_comments(bytes: &[u8]) -> AppResult<Vec<Comment>> {
    let root: Item = serde_json::from_slice(bytes)?;
    let mut top: Vec<Comment> = root
        .children
        .iter()
        .filter_map(|c| {
            let text = strip_html(c.text.as_deref()?);
            (text.chars().count() >= MIN_COMMENT_CHARS).then(|| Comment {
                author: c.author.clone().unwrap_or_else(|| "anonymous".into()),
                text: truncate_chars(&text, MAX_COMMENT_CHARS),
                replies: descendants(c),
            })
        })
        .collect();
    // Stable: equally discussed comments keep the thread's order.
    top.sort_by(|a, b| b.replies.cmp(&a.replies));
    let mut total = 0;
    let mut out = Vec::new();
    for c in top.into_iter().take(MAX_COMMENTS) {
        let n = c.text.chars().count();
        if total + n > MAX_TOTAL_CHARS {
            break;
        }
        total += n;
        out.push(c);
    }
    Ok(out)
}

/// Fetch and parse the thread behind `discussion_url`; `Ok(vec![])` when it
/// is not an HN thread.
pub async fn fetch(discussion_url: &str) -> AppResult<Vec<Comment>> {
    let Some(id) = thread_id(discussion_url) else { return Ok(vec![]) };
    let url = format!("https://hn.algolia.com/api/v1/items/{id}");
    let res = http::send("Hacker News", http::FEEDS.get(&url)).await?;
    let bytes = res.bytes().await?;
    if bytes.len() > MAX_BYTES {
        return Err(AppError::External("the Hacker News thread is larger than 8 MB".into()));
    }
    parse_comments(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thread_ids_only_from_hn_item_urls() {
        assert_eq!(thread_id("https://news.ycombinator.com/item?id=4512").as_deref(), Some("4512"));
        assert_eq!(thread_id("https://news.ycombinator.com/item?id=1&x=2").as_deref(), Some("1"));
        assert!(thread_id("https://news.ycombinator.com/item?id=1x").is_none());
        assert!(thread_id("https://evil.com/item?id=1").is_none());
        assert!(thread_id("https://lobste.rs/s/abc").is_none());
        assert!(thread_id("not a url").is_none());
    }

    fn long(s: &str) -> String {
        format!("{s} — {}", "and more detail here ".repeat(3))
    }

    #[test]
    fn keeps_most_discussed_top_level_comments_as_text() {
        let body = serde_json::json!({
            "id": 1, "author": "op", "text": null,
            "children": [
                {"author": "a", "text": format!("<p>{}</p>", long("Quiet &amp; fine")), "children": []},
                {"author": "b", "text": format!("<p>{}</p><p>Second <i>para</i></p>", long("Busy")), "children": [
                    {"author": "c", "text": "reply", "children": [{"author": "d", "text": "deeper", "children": []}]}
                ]},
                {"author": null, "text": null, "children": []},
                {"author": "e", "text": "+1", "children": []}
            ]
        });
        let out = parse_comments(body.to_string().as_bytes()).unwrap();
        assert_eq!(out.len(), 2, "deleted and one-line comments are dropped");
        assert_eq!(out[0].author, "b");
        assert_eq!(out[0].replies, 2);
        assert!(out[0].text.starts_with("Busy"));
        assert!(!out[0].text.contains('<'));
        assert!(out[1].text.starts_with("Quiet & fine"));
    }

    #[test]
    fn caps_count_and_total_length() {
        let kids: Vec<serde_json::Value> = (0..40)
            .map(|i| serde_json::json!({"author": format!("u{i}"), "text": "x".repeat(1000), "children": []}))
            .collect();
        let body = serde_json::json!({"id": 1, "children": kids});
        let out = parse_comments(body.to_string().as_bytes()).unwrap();
        assert!(out.len() <= MAX_COMMENTS);
        assert!(out.iter().map(|c| c.text.chars().count()).sum::<usize>() <= MAX_TOTAL_CHARS);
        assert!(out.iter().all(|c| c.text.chars().count() <= MAX_COMMENT_CHARS));
    }

    #[test]
    fn rejects_malformed_json() {
        assert!(parse_comments(b"nope").is_err());
    }
}
