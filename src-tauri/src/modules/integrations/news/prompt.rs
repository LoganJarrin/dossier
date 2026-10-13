//! The briefing prompt: each story's sources with who published them, what
//! kind of source they are and whether they are first-party for the story.

use std::collections::{HashMap, HashSet};

use super::extract::MAX_ARTICLE_CHARS;
use super::registry::{lookup, SourceKind};
use super::stories::{primary_source, NewsStory, StorySource};
use crate::core::text::truncate_chars;

pub const SYSTEM: &str = "You write a neutral daily briefing about artificial-intelligence news for one reader. \
You receive numbered stories. Each source line names the organisation that published it and its kind: OFFICIAL LAB \
(an AI lab's own blog, research site or newsroom), OFFICIAL PLATFORM (a company's own product, developer or code \
channel), RESEARCH VENUE (arXiv papers are preprints and not peer-reviewed), NEWS (independent press) or COMMUNITY \
(forums, social posts, personal blogs). Each line also says FIRST-PARTY (the organisation the story is about, \
speaking about its own work) or INDEPENDENT. A \"Discussion\" line (for example Hacker News points) only shows how \
much attention a story received: it is never a source of facts and never the subject of the story. \"Article text\" \
is the page the story links to.\n\
How to weigh sources: an official lab or company announcing its own release is authoritative that the release \
happened and for what the company says it is (its name, what it does, availability, licence, size, date). State \
those as facts attributed to the company, for example \"Meta released Muse Wonder, which it describes as…\". \
Performance, benchmark, cost, safety or superiority claims a company makes about its own work (\"best\", \"state of \
the art\", \"outperforms\", \"twice as fast\") are company claims until an independent source confirms them: put them \
in claims_by_source with kind \"company_claim\" and never state them as facts. Findings in a preprint are claims by \
its authors.\n\
Rules: attribute every claim to a named source (\"OpenAI says…\", \"The Verge reports…\"); use no evaluative or \
promotional adjectives (no \"groundbreaking\", \"impressive\", \"worrying\"); do not speculate or add facts that are \
not in the input; write plain, complete sentences; never describe the input itself (no \"the input has no \
excerpt\", \"a post draws attention\", \"a link was shared\"). If the material is too thin to say what something is, \
say only what was announced and by whom.\n\
For each story return: \"story\" (its number); \"headline\" (the news itself, under 14 words, such as \"Meta \
releases Muse Wonder, a video generation model\", never that a post drew attention on an aggregator); \"summary\" \
(2-3 neutral sentences about what happened); \"facts\" (verifiable points stated by more than one source, or by the \
first-party document about its own release); \"claims_by_source\" ([{\"source\", \"claim\", \"kind\"}] where kind is \
\"company_claim\" for a company's claims about its own performance or superiority, \"reported\" for press reporting, \
\"research\" for paper or preprint findings and \"opinion\" for commentary); \"disagreements\" (only claims that \
sources dispute or contradict, or that a source itself calls unsupported; leave it empty when sources agree, and \
never add an entry only because the official source is the sole source or because there is no independent \
reporting yet, since company claims already carry their own label); \"why_it_matters\" (one sentence, framed as \
who is affected, not whether it is good); and \"sources\" ([{\"name\", \"url\"}] copied from the source lines, never \
from Discussion lines). Output: {\"items\":[...]} in the same order as the input.";

/// Article text fetched for a story: (url, text), keyed by cluster id.
pub type Articles = HashMap<String, (String, String)>;

/// Organisation name without a parenthetical, lowercased ("qwen (alibaba)" → "qwen").
pub fn org_key(org: &str) -> String {
    org.split(" (").next().unwrap_or(org).trim().to_lowercase()
}

/// A source is first-party when it is an official channel of the organisation
/// the story is about: the one behind the primary source, or one named in a
/// headline of the story.
pub fn is_first_party(src: &StorySource, story: &NewsStory) -> bool {
    if !src.source_kind.is_official() {
        return false;
    }
    let key = org_key(&src.org);
    if primary_source(&story.sources).is_some_and(|p| org_key(&p.org) == key) {
        return true;
    }
    let first_word = key.split_whitespace().next().unwrap_or_default();
    !first_word.is_empty()
        && std::iter::once(&story.title)
            .chain(story.sources.iter().map(|s| &s.title))
            .any(|t| t.to_lowercase().contains(first_word))
}

/// Sources that describe the story; aggregator threads are discussion only,
/// unless nothing else covers the story.
pub fn content_sources(story: &NewsStory) -> Vec<&StorySource> {
    let real: Vec<&StorySource> = story.sources.iter().filter(|s| s.source_kind != SourceKind::Aggregator).collect();
    if real.is_empty() { story.sources.iter().collect() } else { real }
}

/// (name, url, points) of each aggregator thread for the story, deduplicated.
pub fn discussions(story: &NewsStory) -> Vec<(String, String, Option<i64>)> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for s in &story.sources {
        let thread = s
            .discussion_url
            .clone()
            .or_else(|| (s.source_kind == SourceKind::Aggregator).then(|| s.url.clone()));
        let Some(url) = thread else { continue };
        if !seen.insert(url.clone()) {
            continue;
        }
        let name = lookup(&url).map(|i| i.org).unwrap_or_else(|| s.name.clone());
        out.push((name, url, s.points));
    }
    out
}

pub fn source_line(src: &StorySource, story: &NewsStory) -> String {
    let party = if is_first_party(src, story) { "FIRST-PARTY" } else { "INDEPENDENT" };
    let note = src.note.as_deref().map(|n| format!(", {n}")).unwrap_or_default();
    format!("- {} [{}, {party}{note}] \"{}\" — {}\n", src.org, src.source_kind.label(), src.title, src.url)
}

pub fn build_prompt(stories: &[NewsStory], articles: &Articles) -> String {
    let mut out = String::new();
    for (i, s) in stories.iter().enumerate() {
        out.push_str(&format!("Story {}:\n", i + 1));
        for src in content_sources(s) {
            out.push_str(&source_line(src, s));
        }
        for (name, url, points) in discussions(s) {
            let pts = points.map(|p| format!(", {p} points")).unwrap_or_default();
            out.push_str(&format!("  Discussion (attention only, not a source): {name}{pts} — {url}\n"));
        }
        if let Some(sum) = s.summary.as_deref().filter(|t| !t.trim().is_empty()) {
            out.push_str(&format!("  Excerpt: {}\n", truncate_chars(sum, 500)));
        }
        if let Some((url, text)) = articles.get(&s.cluster_id) {
            let owner = s.sources.iter().find(|x| super::cluster::normalize_url(&x.url).as_deref() == Some(url.as_str()));
            let who = owner
                .map(|o| format!("{}, {}", o.org, if is_first_party(o, s) { "first-party" } else { "independent" }))
                .unwrap_or_else(|| "linked page".into());
            let text = truncate_chars(text, MAX_ARTICLE_CHARS);
            out.push_str(&format!("  Article text ({who}, {url}): {text}\n"));
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(org: &str, kind: SourceKind, url: &str, title: &str) -> StorySource {
        StorySource {
            source_id: org.to_lowercase(),
            name: org.into(),
            kind: crate::modules::integrations::news::registry::FeedKind::Press,
            url: url.into(),
            title: title.into(),
            org: org.into(),
            source_kind: kind,
            note: None,
            discussion_url: None,
            points: None,
        }
    }

    fn story(sources: Vec<StorySource>) -> NewsStory {
        NewsStory {
            cluster_id: "c1".into(),
            title: sources[0].title.clone(),
            url: sources[0].url.clone(),
            summary: None,
            published: "2026-10-12T10:00:00Z".into(),
            points: None,
            source_count: sources.len(),
            sources,
        }
    }

    fn hn_meta_story() -> NewsStory {
        let mut meta = src("Meta", SourceKind::OfficialLab, "https://ai.meta.com/blog/muse-wonder", "Muse Wonder");
        meta.name = "Hacker News (100+ points)".into();
        meta.discussion_url = Some("https://news.ycombinator.com/item?id=9".into());
        meta.points = Some(412);
        story(vec![meta])
    }

    #[test]
    fn labels_the_official_source_as_first_party_and_hn_as_discussion() {
        let s = hn_meta_story();
        let mut articles = Articles::new();
        articles.insert("c1".into(), ("https://ai.meta.com/blog/muse-wonder".into(), "Meta today released Muse Wonder.".into()));
        let p = build_prompt(&[s], &articles);
        assert!(p.contains("- Meta [OFFICIAL LAB, FIRST-PARTY] \"Muse Wonder\" — https://ai.meta.com/blog/muse-wonder"), "{p}");
        assert!(p.contains("Discussion (attention only, not a source): Hacker News, 412 points — https://news.ycombinator.com/item?id=9"));
        assert!(p.contains("Article text (Meta, first-party, https://ai.meta.com/blog/muse-wonder): Meta today released"));
        assert!(!p.contains("Hacker News (100+ points)"), "the feed name is not presented as the source");
    }

    #[test]
    fn press_is_independent_and_preprints_are_flagged() {
        let mut arxiv = src("arXiv", SourceKind::ResearchVenue, "https://arxiv.org/abs/2610.1", "Scaling video diffusion");
        arxiv.note = Some("preprint, not peer-reviewed".into());
        let s = story(vec![
            src("OpenAI", SourceKind::OfficialLab, "https://openai.com/index/gpt-6", "Introducing GPT-6"),
            src("The Verge", SourceKind::News, "https://theverge.com/ai/1", "OpenAI launches GPT-6"),
            arxiv,
        ]);
        let p = build_prompt(&[s], &Articles::new());
        assert!(p.contains("OpenAI [OFFICIAL LAB, FIRST-PARTY]"));
        assert!(p.contains("The Verge [NEWS, INDEPENDENT]"));
        assert!(p.contains("arXiv [RESEARCH VENUE, INDEPENDENT, preprint, not peer-reviewed]"));
    }

    #[test]
    fn another_companys_official_post_is_not_first_party() {
        let s = story(vec![
            src("Meta", SourceKind::OfficialLab, "https://ai.meta.com/blog/llama-5", "Introducing Llama 5"),
            src("NVIDIA", SourceKind::OfficialLab, "https://developer.nvidia.com/blog/x", "Running Llama 5 on Blackwell"),
        ]);
        assert!(is_first_party(&s.sources[0], &s));
        assert!(!is_first_party(&s.sources[1], &s));
    }

    #[test]
    fn system_prompt_separates_releases_from_company_claims() {
        assert!(SYSTEM.contains("authoritative that the release happened"));
        assert!(SYSTEM.contains("\"company_claim\""));
        assert!(SYSTEM.contains("never add an entry only because the official source is the sole source"));
        assert!(SYSTEM.contains("never that a post drew attention on an aggregator"));
    }
}
