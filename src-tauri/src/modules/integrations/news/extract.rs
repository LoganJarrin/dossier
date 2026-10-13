//! Readable text from an article page: Mozilla Readability (via `dom_smoothie`)
//! first, then a plain main-content heuristic for pages it cannot score.

use dom_query::Document;
use dom_smoothie::{Config, Readability, TextMode};

use crate::core::text::{collapse_ws, truncate_chars};

/// Feed excerpts shorter than this are too thin to brief from.
pub const THIN_EXCERPT_CHARS: usize = 300;
/// How much article text goes into the briefing prompt per story.
pub const MAX_ARTICLE_CHARS: usize = 3000;
/// How much article text is kept (and given to on-demand research).
pub const MAX_STORED_CHARS: usize = 6000;
/// Below this the extraction found navigation or a cookie banner, not an article.
const MIN_TEXT_CHARS: usize = 120;
/// Pages with more elements than this are not parsed (keeps memory bounded).
const MAX_ELEMENTS: usize = 9000;

/// True when an excerpt is missing or too short to describe the story.
pub fn is_thin(excerpt: Option<&str>) -> bool {
    excerpt.map_or(0, |s| s.trim().chars().count()) < THIN_EXCERPT_CHARS
}

fn readability(html: &str, url: Option<&str>) -> Option<String> {
    let cfg = Config { max_elements_to_parse: MAX_ELEMENTS, text_mode: TextMode::Formatted, ..Default::default() };
    // A URL that is not absolute only disables link resolution, so retry without it.
    let mut r = Readability::new(html, url, Some(cfg.clone()))
        .or_else(|_| Readability::new(html, None, Some(cfg)))
        .ok()?;
    let article = r.parse().ok()?;
    Some(collapse_ws(&article.text_content))
}

const NOISE: &str = "script, style, noscript, template, svg, nav, header, footer, aside, form, button, iframe, \
[role=navigation], [aria-hidden=true]";

/// Paragraph text inside `<article>`, `<main>` or the body, without chrome.
fn heuristic(html: &str) -> Option<String> {
    let doc = Document::from(html);
    doc.select(NOISE).remove();
    let root = ["article", "main", "[role=main]", "body"]
        .iter()
        .map(|sel| doc.select(sel))
        .find(|s| s.exists())?;
    let paragraphs: Vec<String> = root
        .select("h1, h2, h3, p, li, blockquote, pre")
        .iter()
        .map(|n| collapse_ws(&n.text()))
        .filter(|t| !t.is_empty())
        .collect();
    let text = if paragraphs.is_empty() { collapse_ws(&root.text()) } else { paragraphs.join(" ") };
    Some(text)
}

/// Main text of an HTML page, trimmed to [`MAX_STORED_CHARS`], or `None`
/// when nothing article-like was found.
pub fn extract_text(html: &str, url: Option<&str>) -> Option<String> {
    let text = readability(html, url)
        .filter(|t| t.chars().count() >= MIN_TEXT_CHARS)
        .or_else(|| heuristic(html))?;
    (text.chars().count() >= MIN_TEXT_CHARS).then(|| truncate_chars(&text, MAX_STORED_CHARS))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = "Meta today released Muse Wonder, an open-weights model that generates short videos from text \
and images. The model is available under a research licence on Hugging Face, and the accompanying paper describes a \
two-stage diffusion approach trained on licensed footage. Meta says Muse Wonder outperforms earlier systems on its \
internal benchmark, and it plans to publish an evaluation suite next month so others can reproduce the results.";

    fn page(article: &str) -> String {
        format!(
            "<!doctype html><html><head><title>Introducing Muse Wonder</title><style>.x{{color:red}}</style>\
             <script>var tracking = 'SCRIPT TEXT';</script></head><body>\
             <header><nav><a href='/'>Home</a> <a href='/blog'>NAVIGATION LINK</a></nav></header>\
             <article><h1>Introducing Muse Wonder</h1><p>{article}</p><p>{article}</p></article>\
             <footer>FOOTER COPYRIGHT</footer></body></html>"
        )
    }

    #[test]
    fn detects_thin_excerpts() {
        assert!(is_thin(None));
        assert!(is_thin(Some("   ")));
        assert!(is_thin(Some("Show HN: a short title-only post")));
        assert!(!is_thin(Some(&"x".repeat(THIN_EXCERPT_CHARS))));
    }

    #[test]
    fn extracts_article_text_without_chrome() {
        let text = extract_text(&page(BODY), Some("https://ai.meta.com/blog/muse-wonder/")).unwrap();
        assert!(text.contains("Meta today released Muse Wonder"), "{text}");
        assert!(!text.contains("SCRIPT TEXT"));
        assert!(!text.contains("NAVIGATION LINK"));
        assert!(!text.contains("FOOTER COPYRIGHT"));
    }

    #[test]
    fn heuristic_reads_paragraphs_in_main() {
        let html = format!("<html><body><nav>MENU</nav><main><p>{BODY}</p></main><aside>SIDEBAR</aside></body></html>");
        let text = heuristic(&html).unwrap();
        assert!(text.starts_with("Meta today released"));
        assert!(!text.contains("MENU") && !text.contains("SIDEBAR"));
    }

    #[test]
    fn trims_long_articles_and_rejects_empty_pages() {
        let long = BODY.repeat(60);
        let text = extract_text(&page(&long), None).unwrap();
        assert!(text.chars().count() <= MAX_STORED_CHARS);
        assert!(extract_text("<html><body><nav>Only a menu</nav></body></html>", None).is_none());
    }
}
