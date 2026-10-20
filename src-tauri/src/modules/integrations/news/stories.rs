//! Stories: news items grouped by cluster, each source classified by the
//! registry, ordered by the diversity-aware score in `rank`.

use std::collections::{BTreeMap, HashSet};

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;

use super::rank;
use super::registry::{classify, FeedKind, SourceKind};
use crate::core::error::AppResult;

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StorySource {
    pub source_id: String,
    /// The feed the item came from (e.g. "Hacker News (100+ points)").
    pub name: String,
    /// The configured kind of that feed.
    pub kind: FeedKind,
    pub url: String,
    pub title: String,
    /// Who published `url`, from the source registry (e.g. "Meta").
    pub org: String,
    /// Registry kind of `url`: official_lab, official_platform, research_venue, news, aggregator, community.
    pub source_kind: SourceKind,
    pub note: Option<String>,
    /// Aggregator thread for this item, kept apart from the story itself.
    pub discussion_url: Option<String>,
    pub points: Option<i64>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct NewsStory {
    pub cluster_id: String,
    pub title: String,
    pub url: String,
    pub summary: Option<String>,
    pub published: String,
    pub points: Option<i64>,
    pub source_count: usize,
    pub sources: Vec<StorySource>,
}

/// The best source to treat as the story itself: an official channel first,
/// then a research venue, press, other sites, and an aggregator link last.
pub fn primary_source(sources: &[StorySource]) -> Option<&StorySource> {
    sources.iter().min_by_key(|s| s.source_kind.rank())
}

type ItemRow = (String, String, String, Option<String>, String, Option<i64>, String, String, FeedKind, Option<String>);

/// Items of the clusters matched by `filter` (a condition on `cluster_id`),
/// grouped into stories in no particular order.
fn load(c: &Connection, filter: &str, arg: &str) -> AppResult<Vec<NewsStory>> {
    let sql = format!(
        "SELECT i.cluster_id, i.url, i.title, i.summary, i.published, i.points, i.source_id, i.source_name,
                COALESCE(s.kind, 'press'), i.discussion_url
         FROM integrations_news_items i
         LEFT JOIN integrations_news_sources s ON s.id = i.source_id
         WHERE i.cluster_id {filter}
         ORDER BY i.published"
    );
    let mut st = c.prepare(&sql)?;
    let rows = st.query_map([arg], |r| {
        Ok::<ItemRow, rusqlite::Error>((
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get(4)?,
            r.get(5)?,
            r.get(6)?,
            r.get(7)?,
            r.get(8)?,
            r.get(9)?,
        ))
    })?;
    let mut map: BTreeMap<String, NewsStory> = BTreeMap::new();
    for row in rows {
        let (cluster, url, title, summary, published, points, source_id, name, kind, discussion_url) = row?;
        let story = map.entry(cluster.clone()).or_insert_with(|| NewsStory {
            cluster_id: cluster,
            title: title.clone(),
            url: url.clone(),
            summary: summary.clone(),
            published: published.clone(),
            points: None,
            source_count: 0,
            sources: Vec::new(),
        });
        if story.summary.is_none() {
            story.summary = summary;
        }
        story.points = match (story.points, points) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        let info = classify(&url, &name, kind);
        story.sources.push(StorySource {
            source_id,
            name,
            kind,
            url,
            title,
            org: info.org,
            source_kind: info.kind,
            note: info.note.map(str::to_string),
            discussion_url,
            points,
        });
    }
    Ok(map
        .into_values()
        .map(|mut s| {
            s.source_count = s.sources.iter().map(|x| x.source_id.as_str()).collect::<HashSet<_>>().len();
            if let Some(best) = primary_source(&s.sources) {
                s.url = best.url.clone();
                s.title = best.title.clone();
            }
            s
        })
        .collect())
}

/// Stories (clusters) with at least one item published since `since`, best
/// first by [`rank::score`]: distinct outlets and kinds of source count most,
/// aggregator points only a little.
pub fn stories(c: &Connection, since: &str) -> AppResult<Vec<NewsStory>> {
    let all = load(c, "IN (SELECT cluster_id FROM integrations_news_items WHERE published >= ?1)", since)?;
    Ok(rank::rank(all, Utc::now()))
}

/// One story by cluster id, whatever its age.
pub fn story(c: &Connection, cluster_id: &str) -> AppResult<Option<NewsStory>> {
    Ok(load(c, "= ?1", cluster_id)?.into_iter().next())
}

/// The cluster an item URL (already normalised) belongs to.
pub fn cluster_for_url(c: &Connection, url: &str) -> AppResult<Option<String>> {
    Ok(c
        .query_row("SELECT cluster_id FROM integrations_news_items WHERE url = ?1", [url], |r| r.get(0))
        .optional()?)
}
