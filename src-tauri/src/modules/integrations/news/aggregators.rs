//! Aggregator feeds whose items link out, handled like Hacker News: the linked
//! article is the story and the aggregator page is only the discussion.
//! Techmeme links each item to its own permalink and names the article in the
//! description; Lobsters links the article and puts its thread in `<comments>`.
//! General tech feeds are also narrowed to AI stories here.

use reqwest::Url;

use super::registry::{lookup, SourceKind};
use crate::core::text::html_unescape;

/// Built-in feeds that cover all of tech, so only AI items are kept.
pub const AI_FILTERED_SOURCES: [&str; 2] = ["techmeme", "404media"];

/// The story an item is about, after resolving aggregator links.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub url: String,
    pub title: String,
    pub discussion_url: Option<String>,
}

fn host(url: &str) -> Option<String> {
    let u = Url::parse(url.trim()).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    let h = u.host_str()?.to_lowercase();
    Some(h.strip_prefix("www.").unwrap_or(&h).to_string())
}

pub fn is_aggregator_url(url: &str) -> bool {
    lookup(url).is_some_and(|i| i.kind == SourceKind::Aggregator)
}

fn is_techmeme(url: &str) -> bool {
    host(url).is_some_and(|h| h == "techmeme.com" || h.ends_with(".techmeme.com"))
}

/// The first link in an item's HTML that leaves the aggregator (Techmeme puts
/// the article's link first, then its own permalink and the outlet's homepage).
pub fn first_external_href(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(pos) = lower[from..].find("href=") {
        let start = from + pos + 5;
        from = start;
        let quote = html[start..].chars().next()?;
        let (body_start, end) = if quote == '"' || quote == '\'' {
            let rest = &html[start + 1..];
            (start + 1, start + 1 + rest.find(quote)?)
        } else {
            let rest = &html[start..];
            (start, start + rest.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(rest.len()))
        };
        let href = html_unescape(html[body_start..end].trim());
        if host(&href).is_some() && !is_aggregator_url(&href) && !is_techmeme(&href) {
            return Some(href);
        }
    }
    None
}

/// Drop Techmeme's trailing byline: "Lab ships X (Jane Doe/Bloomberg)" → "Lab ships X".
pub fn strip_attribution(title: &str) -> String {
    let t = title.trim();
    if let (true, Some(open)) = (t.ends_with(')'), t.rfind(" (")) {
        let inner = &t[open + 2..t.len() - 1];
        if !inner.is_empty() && inner.chars().count() <= 80 && !inner.contains(['(', ')']) {
            return t[..open].trim_end().to_string();
        }
    }
    t.to_string()
}

/// Resolve one feed entry. `link` is its main link, `id` its guid, `comments`
/// its RSS `<comments>` link and `raw_summary` its description HTML.
pub fn resolve(link: &str, id: &str, comments: Option<&str>, raw_summary: Option<&str>, title: &str) -> Resolved {
    if is_techmeme(link) {
        let target = raw_summary.and_then(first_external_href);
        return Resolved {
            url: target.unwrap_or_else(|| link.to_string()),
            title: strip_attribution(title),
            discussion_url: Some(link.to_string()),
        };
    }
    let thread = comments
        .filter(|c| is_aggregator_url(c))
        .or_else(|| (id.starts_with("http") && is_aggregator_url(id)).then_some(id))
        .filter(|t| !is_aggregator_url(link) && *t != link)
        .map(str::to_string);
    Resolved { url: link.to_string(), title: title.to_string(), discussion_url: thread }
}

const AI_WORDS: &[&str] = &[
    "ai", "agi", "genai", "llm", "llms", "chatbot", "chatbots", "chatgpt", "openai", "anthropic", "claude", "gemini",
    "deepmind", "copilot", "nvidia", "gpu", "gpus", "neural", "agentic", "mistral", "llama", "deepseek", "qwen", "grok",
    "xai", "perplexity", "midjourney", "superintelligence", "inference", "transformer", "transformers", "diffusion",
];
const AI_PHRASES: &[&str] = &[
    "artificial intelligence", "machine learning", "deep learning", "data center", "data centre", "hugging face",
    "language model", "foundation model", "generative", "ai agent", "a.i.",
];

/// Whether a general-tech item is about AI (word match, so "said" is not "ai").
pub fn looks_ai(text: &str) -> bool {
    let lower = text.to_lowercase();
    if AI_PHRASES.iter().any(|p| lower.contains(p)) {
        return true;
    }
    lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| AI_WORDS.contains(&w) || (w.starts_with("gpt") && w.len() <= 6))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TECHMEME: &str = r#"<A HREF="https://www.wsj.com/cio-journal/startup-launches-model?st=Xj&amp;reflink=share"><IMG SRC="http://www.techmeme.com/261019/i21.jpg"></A>
<P><A HREF="https://www.techmeme.com/261019/p21#a261019p21" TITLE="Techmeme permalink"></A> Belle Lin / <A HREF="https://www.wsj.com/">Wall Street Journal</A>"#;

    #[test]
    fn techmeme_items_resolve_to_the_article() {
        let r = resolve(
            "https://www.techmeme.com/261019/p21#a261019p21",
            "https://www.techmeme.com/261019/p21#a261019p21",
            None,
            Some(TECHMEME),
            "doubleAI releases a code model (Belle Lin/Wall Street Journal)",
        );
        assert_eq!(r.url, "https://www.wsj.com/cio-journal/startup-launches-model?st=Xj&reflink=share");
        assert_eq!(r.title, "doubleAI releases a code model");
        assert_eq!(r.discussion_url.as_deref(), Some("https://www.techmeme.com/261019/p21#a261019p21"));
    }

    #[test]
    fn techmeme_without_a_link_stays_on_the_permalink() {
        let r = resolve("https://www.techmeme.com/x", "", None, Some("<p>No links</p>"), "Title (Outlet)");
        assert_eq!(r.url, "https://www.techmeme.com/x");
        assert_eq!(r.title, "Title");
    }

    #[test]
    fn lobsters_comments_become_the_discussion() {
        let r = resolve(
            "https://mistral.ai/news/timestral/",
            "https://lobste.rs/s/7r9dcc",
            Some("https://lobste.rs/s/7r9dcc/timestral_mistral_s_time_series"),
            None,
            "Timestral",
        );
        assert_eq!(r.url, "https://mistral.ai/news/timestral/");
        assert_eq!(r.discussion_url.as_deref(), Some("https://lobste.rs/s/7r9dcc/timestral_mistral_s_time_series"));
        let by_guid = resolve("https://a.dev/x", "https://lobste.rs/s/abc", None, None, "T");
        assert_eq!(by_guid.discussion_url.as_deref(), Some("https://lobste.rs/s/abc"));
    }

    #[test]
    fn ordinary_items_are_unchanged() {
        let r = resolve("https://openai.com/index/x", "urn:uuid:1", Some("https://openai.com/index/x#comments"), None, "X (beta)");
        assert_eq!(r, Resolved { url: "https://openai.com/index/x".into(), title: "X (beta)".into(), discussion_url: None });
    }

    #[test]
    fn attribution_stripping_is_conservative() {
        assert_eq!(strip_attribution("Foo bar (Jane/Bloomberg)"), "Foo bar");
        assert_eq!(strip_attribution("No byline"), "No byline");
        assert_eq!(strip_attribution("Nested (a (b))"), "Nested (a (b))");
    }

    #[test]
    fn ai_filter_matches_words_not_substrings() {
        assert!(looks_ai("Character.AI files for Chapter 11"));
        assert!(looks_ai("Nvidia's Vera team on agentic workloads"));
        assert!(looks_ai("A new artificial intelligence lab opens"));
        assert!(looks_ai("OpenAI ships GPT-6"));
        assert!(!looks_ai("Vinted faces an influx of listings, the company said"));
        assert!(!looks_ai("Telecoms explore a direct-to-device satellite bid"));
    }
}
