//! Neutral daily AI briefing: top clusters (+ linked article text when the
//! feed excerpt is thin) → `core::llm` → validated JSON.

use std::collections::HashSet;

use chrono::Utc;
use serde::{Deserialize, Serialize};

use super::article;
use super::rank;
use super::prompt::{build_prompt, content_sources, discussions, is_first_party, SYSTEM};
use super::store::NewsStory;
use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::llm::{self, LlmOptions};
use crate::core::text::truncate_chars;
use crate::core::time::now_utc;

pub const MAX_STORIES: usize = 8;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, specta::Type)]
pub struct SourceRef {
    /// The publishing organisation (e.g. "Meta"), or the aggregator for a discussion.
    pub name: String,
    pub url: String,
    /// Registry kind: official_lab, official_platform, research_venue, news, aggregator, community.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// "source" for coverage of the story, "discussion" for an aggregator thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default)]
    pub first_party: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Aggregator points, for discussion chips.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<i64>,
}

pub const CLAIM_KINDS: [&str; 4] = ["company_claim", "reported", "research", "opinion"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, specta::Type)]
pub struct Claim {
    pub source: String,
    pub claim: String,
    /// One of [`CLAIM_KINDS`]; "company_claim" marks a company's own unconfirmed claim.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct BriefingItem {
    #[serde(default)]
    pub story: Option<usize>,
    /// The story's cluster, for on-demand research; absent on older briefings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cluster_id: Option<String>,
    pub headline: String,
    pub summary: String,
    #[serde(default)]
    pub facts: Vec<String>,
    #[serde(default)]
    pub claims_by_source: Vec<Claim>,
    #[serde(default)]
    pub disagreements: Vec<String>,
    #[serde(default)]
    pub why_it_matters: String,
    #[serde(default)]
    pub sources: Vec<SourceRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Briefing {
    pub generated_at: String,
    pub story_count: usize,
    pub items: Vec<BriefingItem>,
}

#[derive(Deserialize)]
struct ModelOut {
    items: Vec<BriefingItem>,
}

/// The story's sources with registry metadata, then its discussion threads.
pub fn story_refs(story: &NewsStory) -> (Vec<SourceRef>, Vec<SourceRef>) {
    let mut seen = HashSet::new();
    let sources = content_sources(story)
        .into_iter()
        .filter(|s| seen.insert(s.url.clone()))
        .map(|s| SourceRef {
            name: s.org.clone(),
            url: s.url.clone(),
            kind: Some(s.source_kind.as_str().to_string()),
            role: Some("source".into()),
            first_party: is_first_party(s, story),
            note: s.note.clone(),
            points: None,
        })
        .collect();
    let threads = discussions(story)
        .into_iter()
        .map(|(name, url, points)| SourceRef {
            name,
            url,
            kind: Some("aggregator".into()),
            role: Some("discussion".into()),
            first_party: false,
            note: None,
            points,
        })
        .collect();
    (sources, threads)
}

pub fn clean_claim_kind(kind: Option<String>) -> Option<String> {
    kind.map(|k| k.trim().to_lowercase()).filter(|k| CLAIM_KINDS.contains(&k.as_str()))
}

pub fn clean(v: Vec<String>, max: usize) -> Vec<String> {
    v.into_iter()
        .map(|s| truncate_chars(s.trim(), 400))
        .filter(|s| !s.is_empty())
        .take(max)
        .collect()
}

/// Parse and validate model output. Sources are restricted to URLs we sent,
/// falling back to the story's real sources, so links are never invented.
pub fn validate(json: &str, stories: &[NewsStory]) -> AppResult<Vec<BriefingItem>> {
    let out: ModelOut = serde_json::from_str(json)
        .map_err(|e| AppError::External(format!("the briefing JSON was malformed: {e}")))?;
    let mut used = HashSet::new();
    let mut items = Vec::new();
    for (pos, mut it) in out.items.into_iter().enumerate() {
        let idx = it.story.and_then(|n| n.checked_sub(1)).unwrap_or(pos);
        let Some(story) = stories.get(idx) else { continue };
        if !used.insert(idx) || it.headline.trim().is_empty() || it.summary.trim().is_empty() {
            continue;
        }
        let (real, threads) = story_refs(story);
        let picked: HashSet<String> = it.sources.into_iter().map(|s| s.url).collect();
        let mut sources: Vec<SourceRef> = real.iter().filter(|s| picked.contains(&s.url)).cloned().collect();
        if sources.is_empty() {
            sources = real;
        }
        sources.extend(threads);
        it.story = Some(idx + 1);
        it.cluster_id = Some(story.cluster_id.clone());
        it.headline = truncate_chars(it.headline.trim(), 160);
        it.summary = truncate_chars(it.summary.trim(), 900);
        it.facts = clean(it.facts, 8);
        it.disagreements = clean(it.disagreements, 6);
        it.why_it_matters = truncate_chars(it.why_it_matters.trim(), 300);
        it.claims_by_source = it
            .claims_by_source
            .into_iter()
            .filter(|c| !c.source.trim().is_empty() && !c.claim.trim().is_empty())
            .take(10)
            .map(|c| Claim { kind: clean_claim_kind(c.kind), ..c })
            .collect();
        it.sources = sources;
        items.push(it);
    }
    if items.is_empty() && !stories.is_empty() {
        return Err(AppError::External("the briefing came back empty".into()));
    }
    Ok(items)
}

pub async fn build(db: &Db, ranked: &[NewsStory]) -> AppResult<Briefing> {
    // Diversity-aware pick: caps per feed and on aggregator-only stories.
    let top = rank::select(ranked, Utc::now(), MAX_STORIES);
    if top.is_empty() {
        return Ok(Briefing { generated_at: now_utc(), story_count: 0, items: vec![] });
    }
    // Only the stories going into the briefing, and only when their excerpt is thin.
    let articles = article::texts_for(db, &top).await;
    let opts = LlmOptions { max_tokens: 6000, json: true, ..Default::default() };
    let json = llm::complete(SYSTEM, &build_prompt(&top, &articles), &opts).await?;
    let items = validate(&json, &top)?;
    Ok(Briefing { generated_at: now_utc(), story_count: top.len(), items })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::integrations::news::registry::SourceKind;
    use crate::modules::integrations::news::stories::StorySource;

    fn source(id: &str, org: &str, kind: SourceKind, url: String) -> StorySource {
        StorySource {
            source_id: id.into(),
            name: org.into(),
            kind: crate::modules::integrations::news::registry::FeedKind::Press,
            url,
            title: format!("{org} post"),
            org: org.into(),
            source_kind: kind,
            note: None,
            discussion_url: None,
            points: None,
        }
    }

    fn story(n: &str) -> NewsStory {
        let mut verge = source("verge", "The Verge", SourceKind::News, format!("https://v.com/{n}"));
        verge.discussion_url = Some(format!("https://news.ycombinator.com/item?id={n}"));
        verge.points = Some(300);
        NewsStory {
            cluster_id: n.into(),
            title: format!("Title {n}"),
            url: format!("https://a.com/{n}"),
            summary: Some("Excerpt".into()),
            published: "2026-10-06T10:00:00Z".into(),
            points: Some(300),
            source_count: 2,
            sources: vec![source("openai", "OpenAI", SourceKind::OfficialLab, format!("https://a.com/{n}")), verge],
        }
    }

    #[test]
    fn refs_carry_kind_first_party_and_discussion() {
        let (sources, threads) = story_refs(&story("1"));
        assert_eq!(sources.len(), 2);
        assert_eq!(sources[0].name, "OpenAI");
        assert_eq!(sources[0].kind.as_deref(), Some("official_lab"));
        assert!(sources[0].first_party);
        assert!(!sources[1].first_party);
        assert_eq!(threads.len(), 1);
        assert_eq!(threads[0].name, "Hacker News");
        assert_eq!(threads[0].role.as_deref(), Some("discussion"));
        assert_eq!(threads[0].points, Some(300));
    }

    #[test]
    fn validates_and_restricts_sources() {
        let stories = vec![story("1"), story("2")];
        let json = r#"{"items":[
          {"story":1,"headline":"OpenAI releases a model","summary":"OpenAI says it released a model.",
           "facts":["Released on Monday"," "],
           "claims_by_source":[{"source":"OpenAI","claim":"Faster","kind":"Company_Claim"},{"source":"","claim":"x"},
             {"source":"The Verge","claim":"Shipped","kind":"rumour"}],
           "disagreements":[],"why_it_matters":"Developers using the API are affected.",
           "sources":[{"name":"Fake","url":"https://evil.com"}]},
          {"story":1,"headline":"dup","summary":"dup"},
          {"story":2,"headline":"Second","summary":"S.","sources":[{"name":"The Verge","url":"https://v.com/2"}]},
          {"story":7,"headline":"out of range","summary":"x"}
        ]}"#;
        let items = validate(json, &stories).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].facts, vec!["Released on Monday"]);
        assert_eq!(items[0].claims_by_source.len(), 2);
        assert_eq!(items[0].claims_by_source[0].kind.as_deref(), Some("company_claim"));
        assert_eq!(items[0].claims_by_source[1].kind, None, "unknown claim kinds are dropped");
        assert_eq!(items[0].sources.len(), 3, "invented URL replaced by the real sources, plus the discussion");
        let urls: Vec<&str> = items[1].sources.iter().map(|s| s.url.as_str()).collect();
        assert_eq!(urls, vec!["https://v.com/2", "https://news.ycombinator.com/item?id=2"]);
        assert_eq!(items[1].sources[0].name, "The Verge");
        assert_eq!(items[1].cluster_id.as_deref(), Some("2"));
    }

    #[test]
    fn old_stored_briefings_still_parse() {
        let old = r#"{"items":[{"headline":"h","summary":"s","claims_by_source":[{"source":"a","claim":"b"}],
          "sources":[{"name":"OpenAI","url":"https://a.com/1"}]}]}"#;
        let out: ModelOut = serde_json::from_str(old).unwrap();
        assert!(!out.items[0].sources[0].first_party);
        assert_eq!(out.items[0].claims_by_source[0].kind, None);
    }

    #[test]
    fn rejects_malformed_or_empty() {
        let stories = vec![story("1")];
        assert!(validate("{\"items\":[{\"headline\":1}]}", &stories).is_err());
        assert!(validate("{\"items\":[]}", &stories).is_err());
    }
}
