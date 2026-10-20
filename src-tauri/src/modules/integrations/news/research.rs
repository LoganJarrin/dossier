//! On-demand research on one story: full text of its sources, the Hacker News
//! discussion and (on the CLI path) web search → `core::llm` → validated JSON,
//! cached per cluster.

use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};
use std::time::Duration as StdDuration;

use chrono::{Duration, Utc};
use reqwest::Url;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::article::{self, is_public_http_url};
use super::briefing::{clean, clean_claim_kind, story_refs, Claim, SourceRef};
use super::hn_comments;
use super::research_prompt::{build_prompt, hn_thread, research_targets, system};
use super::stories::{self, NewsStory};
use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::llm::{self, LlmOptions};
use crate::core::text::truncate_chars;
use crate::core::time::{fmt_utc, now_utc};

const MAX_ITEMS: usize = 8;
const MAX_WEB_SOURCES: usize = 10;
const KEEP_DAYS: i64 = 30;
const TIMEOUT_NO_WEB: StdDuration = StdDuration::from_secs(300);
const TIMEOUT_WEB: StdDuration = StdDuration::from_secs(600);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ResearchInputs {
    /// Source articles whose full text was read.
    pub articles: usize,
    /// Hacker News comments read.
    pub comments: usize,
    /// The model could search the web (CLI path).
    pub web: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Research {
    pub cluster_id: String,
    pub generated_at: String,
    pub headline: String,
    pub background: String,
    pub whats_new: String,
    pub key_details: Vec<String>,
    pub claims_by_source: Vec<Claim>,
    pub skeptical_takes: Vec<String>,
    pub community_views: Vec<String>,
    pub open_questions: Vec<String>,
    pub watch_next: Vec<String>,
    /// The story's own sources the research relied on, plus discussion threads.
    pub sources: Vec<SourceRef>,
    /// Pages the model opened through web search (role "web"), not verified by Dossier.
    pub web_sources: Vec<SourceRef>,
    pub inputs: ResearchInputs,
}

#[derive(Deserialize, Default)]
struct RefIn {
    #[serde(default)]
    name: String,
    #[serde(default)]
    url: String,
}

#[derive(Deserialize)]
struct ModelOut {
    #[serde(default)]
    headline: String,
    #[serde(default)]
    background: String,
    #[serde(default)]
    whats_new: String,
    #[serde(default)]
    key_details: Vec<String>,
    #[serde(default)]
    claims_by_source: Vec<Claim>,
    #[serde(default)]
    skeptical_takes: Vec<String>,
    #[serde(default)]
    community_views: Vec<String>,
    #[serde(default)]
    open_questions: Vec<String>,
    #[serde(default)]
    watch_next: Vec<String>,
    #[serde(default)]
    sources: Vec<RefIn>,
    #[serde(default)]
    web_sources: Vec<RefIn>,
}

/// Pages from web search: public http(s) only, not already a story source,
/// deduplicated. Dropped entirely when the model had no web access.
fn web_refs(raw: Vec<RefIn>, known: &HashSet<String>, web: bool) -> Vec<SourceRef> {
    if !web {
        return vec![];
    }
    let mut seen = HashSet::new();
    raw.into_iter()
        .filter_map(|r| {
            let url = Url::parse(r.url.trim()).ok().filter(is_public_http_url)?;
            let host = url.host_str()?.trim_start_matches("www.").to_string();
            let url = url.to_string();
            if known.contains(&url) || !seen.insert(url.clone()) || url.len() > 2000 {
                return None;
            }
            let name = truncate_chars(r.name.trim(), 120);
            Some(SourceRef {
                name: if name.is_empty() { host } else { name },
                url,
                kind: None,
                role: Some("web".into()),
                first_party: false,
                note: Some("found by web search".into()),
                points: None,
            })
        })
        .take(MAX_WEB_SOURCES)
        .collect()
}

/// Parse and validate model output. Story sources are restricted to URLs we
/// sent (falling back to all of them), so links are never invented.
pub fn validate(json: &str, story: &NewsStory, inputs: ResearchInputs) -> AppResult<Research> {
    let out: ModelOut = serde_json::from_str(json)
        .map_err(|e| AppError::External(format!("the research JSON was malformed: {e}")))?;
    let background = truncate_chars(out.background.trim(), 1500);
    let whats_new = truncate_chars(out.whats_new.trim(), 1500);
    if background.is_empty() && whats_new.is_empty() {
        return Err(AppError::External("the research came back empty".into()));
    }
    let (real, threads) = story_refs(story);
    let picked: HashSet<String> = out.sources.into_iter().map(|s| s.url).collect();
    let mut sources: Vec<SourceRef> = real.iter().filter(|s| picked.contains(&s.url)).cloned().collect();
    if sources.is_empty() {
        sources = real.clone();
    }
    sources.extend(threads.iter().cloned());
    let known: HashSet<String> = real.iter().chain(threads.iter()).map(|s| s.url.clone()).collect();
    let headline = Some(truncate_chars(out.headline.trim(), 160)).filter(|h| !h.is_empty());
    Ok(Research {
        cluster_id: story.cluster_id.clone(),
        generated_at: now_utc(),
        headline: headline.unwrap_or_else(|| story.title.clone()),
        background,
        whats_new,
        key_details: clean(out.key_details, MAX_ITEMS),
        claims_by_source: out
            .claims_by_source
            .into_iter()
            .filter(|c| !c.source.trim().is_empty() && !c.claim.trim().is_empty())
            .take(MAX_ITEMS + 2)
            .map(|c| Claim {
                source: truncate_chars(c.source.trim(), 120),
                claim: truncate_chars(c.claim.trim(), 400),
                kind: clean_claim_kind(c.kind),
            })
            .collect(),
        skeptical_takes: clean(out.skeptical_takes, MAX_ITEMS),
        community_views: if inputs.comments > 0 { clean(out.community_views, MAX_ITEMS) } else { vec![] },
        open_questions: clean(out.open_questions, MAX_ITEMS),
        watch_next: clean(out.watch_next, MAX_ITEMS),
        sources,
        web_sources: web_refs(out.web_sources, &known, inputs.web),
        inputs,
    })
}

pub fn cached(c: &Connection, cluster_id: &str) -> AppResult<Option<Research>> {
    let json: Option<String> = c
        .query_row("SELECT json FROM integrations_news_research WHERE cluster_id = ?1", [cluster_id], |r| r.get(0))
        .optional()?;
    Ok(json.and_then(|j| match serde_json::from_str(&j) {
        Ok(r) => Some(r),
        Err(e) => {
            log::warn!("stored news research for {cluster_id} is unreadable: {e}");
            None
        }
    }))
}

pub fn save(c: &Connection, r: &Research) -> AppResult<()> {
    c.execute(
        "INSERT INTO integrations_news_research(cluster_id, json, generated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(cluster_id) DO UPDATE SET json = excluded.json, generated_at = excluded.generated_at",
        params![r.cluster_id, serde_json::to_string(r)?, r.generated_at],
    )?;
    c.execute(
        "DELETE FROM integrations_news_research WHERE generated_at < ?1",
        [fmt_utc(Utc::now() - Duration::days(KEEP_DAYS))],
    )?;
    Ok(())
}

static IN_FLIGHT: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

/// Marks a cluster as being researched until dropped.
struct Running(String);

impl Running {
    fn start(id: &str) -> AppResult<Self> {
        let mut set = IN_FLIGHT.lock().map_err(|_| AppError::Internal("research lock poisoned".into()))?;
        if !set.insert(id.to_string()) {
            return Err(AppError::Conflict("Research on this story is already running.".into()));
        }
        Ok(Self(id.to_string()))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Ok(mut set) = IN_FLIGHT.lock() {
            set.remove(&self.0);
        }
    }
}

/// Research one story now and cache the result.
pub async fn run(db: &Db, cluster_id: &str) -> AppResult<Research> {
    let _running = Running::start(cluster_id)?;
    let id = cluster_id.to_string();
    let story = db
        .call(move |c| stories::story(c, &id))
        .await?
        .ok_or_else(|| AppError::not_found("news story"))?;
    let urls: Vec<String> = research_targets(&story).into_iter().map(|(u, _)| u).collect();
    let texts = article::texts_for_urls(db, urls).await;
    let comments = match hn_thread(&story) {
        Some(thread) => hn_comments::fetch(&thread).await.unwrap_or_else(|e| {
            log::warn!("news research: Hacker News comments unavailable: {e}");
            vec![]
        }),
        None => vec![],
    };
    // Web search exists only on the CLI path; the API path stays tool-less.
    let web = !llm::has_api_key().await.unwrap_or(false);
    let inputs = ResearchInputs { articles: texts.len(), comments: comments.len(), web };
    let opts = LlmOptions {
        max_tokens: 8000,
        json: true,
        web,
        timeout: Some(if web { TIMEOUT_WEB } else { TIMEOUT_NO_WEB }),
        ..Default::default()
    };
    let json = llm::complete(&system(web), &build_prompt(&story, &texts, &comments), &opts).await?;
    let research = validate(&json, &story, inputs)?;
    let saved = research.clone();
    db.call(move |c| save(c, &saved)).await?;
    Ok(research)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::integrations::news::registry::SourceKind;
    use crate::modules::integrations::news::stories::StorySource;
    

    fn story() -> NewsStory {
        let src = |id: &str, org: &str, kind, url: &str| StorySource {
            source_id: id.into(),
            name: org.into(),
            kind: crate::modules::integrations::news::registry::FeedKind::Press,
            url: url.into(),
            title: format!("{org} post"),
            org: org.into(),
            source_kind: kind,
            note: None,
            discussion_url: None,
            points: None,
        };
        let mut verge = src("verge", "The Verge", SourceKind::News, "https://v.com/1");
        verge.discussion_url = Some("https://news.ycombinator.com/item?id=5".into());
        NewsStory {
            cluster_id: "c1".into(),
            title: "OpenAI ships a model".into(),
            url: "https://openai.com/x".into(),
            summary: None,
            published: "2026-10-19T10:00:00Z".into(),
            points: Some(200),
            source_count: 2,
            sources: vec![src("openai", "OpenAI", SourceKind::OfficialLab, "https://openai.com/x"), verge],
        }
    }

    const OUT: &str = r#"{"headline":"OpenAI ships a model","background":"OpenAI makes models.","whats_new":"A new one.",
      "key_details":["Costs $2"," "],"claims_by_source":[{"source":"OpenAI","claim":"Fastest","kind":"company_claim"},
      {"source":"","claim":"x"}],"skeptical_takes":["No independent benchmark yet"],
      "community_views":["One commenter doubts the price"],"open_questions":["Release date in the EU"],
      "watch_next":["Independent evals"],
      "sources":[{"name":"Fake","url":"https://evil.example/x"},{"name":"The Verge","url":"https://v.com/1"}],
      "web_sources":[{"name":"Paper","url":"https://arxiv.org/abs/2610.1"},{"name":"","url":"http://127.0.0.1/x"},
        {"name":"dup","url":"https://v.com/1"},{"name":"bad","url":"javascript:alert(1)"},{"name":"","url":"https://www.example.org/p"}]}"#;

    #[test]
    fn validates_sources_and_web_refs() {
        let r = validate(OUT, &story(), ResearchInputs { articles: 2, comments: 3, web: true }).unwrap();
        assert_eq!(r.cluster_id, "c1");
        assert_eq!(r.key_details, vec!["Costs $2"]);
        assert_eq!(r.claims_by_source.len(), 1);
        assert_eq!(r.claims_by_source[0].kind.as_deref(), Some("company_claim"));
        let urls: Vec<&str> = r.sources.iter().map(|s| s.url.as_str()).collect();
        assert_eq!(urls, vec!["https://v.com/1", "https://news.ycombinator.com/item?id=5"], "invented URL dropped");
        let web: Vec<&str> = r.web_sources.iter().map(|s| s.url.as_str()).collect();
        assert_eq!(web, vec!["https://arxiv.org/abs/2610.1", "https://www.example.org/p"]);
        assert_eq!(r.web_sources[1].name, "example.org");
        assert_eq!(r.web_sources[0].role.as_deref(), Some("web"));
        assert_eq!(r.community_views.len(), 1);
    }

    #[test]
    fn no_web_or_comments_means_no_web_refs_or_community_views() {
        let r = validate(OUT, &story(), ResearchInputs { articles: 1, comments: 0, web: false }).unwrap();
        assert!(r.web_sources.is_empty());
        assert!(r.community_views.is_empty());
    }

    #[test]
    fn falls_back_to_real_sources_and_rejects_empty() {
        let r = validate(r#"{"whats_new":"x","sources":[]}"#, &story(), ResearchInputs::default()).unwrap();
        assert_eq!(r.sources.len(), 3, "both real sources plus the discussion");
        assert_eq!(r.headline, "OpenAI ships a model");
        assert!(validate(r#"{"headline":"h"}"#, &story(), ResearchInputs::default()).is_err());
        assert!(validate("not json", &story(), ResearchInputs::default()).is_err());
    }

    #[test]
    fn cache_round_trip() {
        let db = crate::modules::test_db();
        db.with(|c| {
            assert!(cached(c, "c1")?.is_none());
            let r = validate(OUT, &story(), ResearchInputs { articles: 2, comments: 3, web: true })?;
            save(c, &r)?;
            let back = cached(c, "c1")?.unwrap();
            assert_eq!(back.whats_new, "A new one.");
            assert_eq!(back.inputs, r.inputs);
            save(c, &r)?;
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn one_run_per_cluster_at_a_time() {
        let a = Running::start("same").unwrap();
        assert!(Running::start("same").is_err());
        drop(a);
        assert!(Running::start("same").is_ok());
    }
}
