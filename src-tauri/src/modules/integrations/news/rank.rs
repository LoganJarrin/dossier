//! Diversity-aware ranking. A story covered by several independent outlets
//! of different kinds outranks one that is merely popular on an aggregator:
//! Hacker News points are a small, log-scaled signal that cannot outweigh a
//! second outlet. The briefing then picks greedily with caps so it is not
//! filled from one feed, one aggregator or one kind of source.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};

use super::prompt::org_key;
use super::registry::{FeedKind, SourceKind};
use super::stories::{primary_source, NewsStory};

/// Each distinct publishing organisation beyond the first.
pub const W_OUTLET: f64 = 3.0;
/// Each distinct kind of source (official, research, news, community) beyond the first.
pub const W_KIND: f64 = 2.0;
/// Each distinct feed beyond the first (capped), so aggregators add a little.
pub const W_FEED: f64 = 0.5;
const MAX_EXTRA_FEEDS: usize = 4;
/// The organisation's own channel is among the sources.
pub const W_OFFICIAL: f64 = 1.5;
/// Fresh stories get up to this much, halving every [`HALF_LIFE_HOURS`].
pub const W_RECENT: f64 = 2.0;
pub const HALF_LIFE_HOURS: f64 = 18.0;
/// Aggregator points: 0.5 per doubling of (1 + points/100), at most this.
pub const MAX_POINTS_BONUS: f64 = 1.5;

/// Briefing caps.
pub const MAX_AGGREGATOR_ONLY: usize = 2;
pub const MAX_PER_FEED: usize = 2;
/// Subtracted per already-picked story whose primary source is the same kind.
pub const KIND_REPEAT_PENALTY: f64 = 0.75;

/// Coarse kind of a source: a lab post and a platform post are one official voice.
fn kind_group(k: SourceKind) -> Option<&'static str> {
    match k {
        SourceKind::OfficialLab | SourceKind::OfficialPlatform => Some("official"),
        SourceKind::ResearchVenue => Some("research"),
        SourceKind::News => Some("news"),
        SourceKind::Community => Some("community"),
        SourceKind::Aggregator => None,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Signals {
    /// Distinct publishing organisations, aggregator pages excluded.
    pub outlets: usize,
    /// Distinct kind groups among those publishers.
    pub kinds: usize,
    /// Distinct feeds the story arrived through.
    pub feeds: usize,
    pub official: bool,
    /// Every item came from an aggregator feed (HN, Techmeme, Lobsters).
    pub aggregator_only: bool,
    pub points: i64,
    pub age_hours: f64,
}

pub fn signals(story: &NewsStory, now: DateTime<Utc>) -> Signals {
    let content = story.sources.iter().filter(|s| s.source_kind != SourceKind::Aggregator);
    let outlets = content.clone().map(|s| org_key(&s.org)).collect::<HashSet<_>>().len();
    let kinds = content.filter_map(|s| kind_group(s.source_kind)).collect::<HashSet<_>>().len();
    let age_hours = DateTime::parse_from_rfc3339(&story.published)
        .map(|t| ((now - t.with_timezone(&Utc)).num_minutes() as f64 / 60.0).max(0.0))
        .unwrap_or(48.0);
    Signals {
        outlets,
        kinds,
        feeds: story.sources.iter().map(|s| s.source_id.as_str()).collect::<HashSet<_>>().len(),
        official: story.sources.iter().any(|s| s.source_kind.is_official()),
        aggregator_only: !story.sources.is_empty() && story.sources.iter().all(|s| s.kind == FeedKind::Aggregator),
        points: story.points.unwrap_or(0).max(0),
        age_hours,
    }
}

pub fn points_bonus(points: i64) -> f64 {
    (0.5 * (1.0 + points.max(0) as f64 / 100.0).log2()).clamp(0.0, MAX_POINTS_BONUS)
}

pub fn score_signals(s: &Signals) -> f64 {
    let extra = |n: usize| n.saturating_sub(1) as f64;
    W_OUTLET * extra(s.outlets)
        + W_KIND * extra(s.kinds)
        + W_FEED * extra(s.feeds.min(MAX_EXTRA_FEEDS + 1))
        + if s.official { W_OFFICIAL } else { 0.0 }
        + points_bonus(s.points)
        + W_RECENT * 0.5f64.powf(s.age_hours / HALF_LIFE_HOURS)
}

pub fn score(story: &NewsStory, now: DateTime<Utc>) -> f64 {
    score_signals(&signals(story, now))
}

/// All stories, best first; ties go to the newer story.
pub fn rank(stories: Vec<NewsStory>, now: DateTime<Utc>) -> Vec<NewsStory> {
    let mut scored: Vec<(f64, NewsStory)> = stories.into_iter().map(|s| (score(&s, now), s)).collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| b.1.published.cmp(&a.1.published)));
    scored.into_iter().map(|(_, s)| s).collect()
}

fn primary_feed(story: &NewsStory) -> &str {
    primary_source(&story.sources).map(|s| s.source_id.as_str()).unwrap_or_default()
}

fn primary_group(story: &NewsStory) -> &'static str {
    primary_source(&story.sources).and_then(|s| kind_group(s.source_kind)).unwrap_or("aggregator")
}

/// Pick up to `max` stories for the briefing: repeatedly the best remaining
/// score, minus a penalty per picked story of the same primary kind, skipping
/// any that would exceed [`MAX_AGGREGATOR_ONLY`] or [`MAX_PER_FEED`].
pub fn select(stories: &[NewsStory], now: DateTime<Utc>, max: usize) -> Vec<NewsStory> {
    let mut pool: Vec<(f64, bool, &NewsStory)> =
        stories.iter().map(|s| { let sig = signals(s, now); (score_signals(&sig), sig.aggregator_only, s) }).collect();
    let mut per_feed: HashMap<&str, usize> = HashMap::new();
    let mut per_group: HashMap<&str, usize> = HashMap::new();
    let mut aggregator_only = 0;
    let mut picked = Vec::new();
    while picked.len() < max {
        let mut best: Option<(usize, f64)> = None;
        for (i, (score, agg_only, story)) in pool.iter().enumerate() {
            if *agg_only && aggregator_only >= MAX_AGGREGATOR_ONLY {
                continue;
            }
            if per_feed.get(primary_feed(story)).copied().unwrap_or(0) >= MAX_PER_FEED {
                continue;
            }
            let repeats = per_group.get(primary_group(story)).copied().unwrap_or(0);
            let adjusted = score - KIND_REPEAT_PENALTY * repeats as f64;
            if best.is_none_or(|(_, b)| adjusted > b) {
                best = Some((i, adjusted));
            }
        }
        let Some((i, _)) = best else { break };
        let (_, agg_only, story) = pool.remove(i);
        *per_feed.entry(primary_feed(story)).or_default() += 1;
        *per_group.entry(primary_group(story)).or_default() += 1;
        if agg_only {
            aggregator_only += 1;
        }
        picked.push(story.clone());
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::integrations::news::stories::StorySource;
    use chrono::Duration;

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-10-19T12:00:00Z").unwrap().with_timezone(&Utc)
    }

    fn src(feed: &str, feed_kind: FeedKind, org: &str, kind: SourceKind) -> StorySource {
        StorySource {
            source_id: feed.into(),
            name: feed.into(),
            kind: feed_kind,
            url: format!("https://{}.example/{}", org.to_lowercase().replace(' ', ""), feed),
            title: format!("{org} story"),
            org: org.into(),
            source_kind: kind,
            note: None,
            discussion_url: None,
            points: None,
        }
    }

    fn story(id: &str, hours_ago: i64, points: Option<i64>, sources: Vec<StorySource>) -> NewsStory {
        NewsStory {
            cluster_id: id.into(),
            title: id.into(),
            url: sources[0].url.clone(),
            summary: None,
            published: (now() - Duration::hours(hours_ago)).to_rfc3339(),
            points,
            source_count: sources.len(),
            sources,
        }
    }

    fn hn_only(id: &str, points: i64) -> NewsStory {
        story(id, 2, Some(points), vec![src("hn", FeedKind::Aggregator, &format!("blog{id}"), SourceKind::Community)])
    }

    fn press(id: &str, feed: &str, org: &str) -> NewsStory {
        story(id, 2, None, vec![src(feed, FeedKind::Press, org, SourceKind::News)])
    }

    #[test]
    fn points_are_log_scaled_and_capped() {
        assert_eq!(points_bonus(0), 0.0);
        assert!((points_bonus(100) - 0.5).abs() < 1e-9);
        assert!((points_bonus(300) - 1.0).abs() < 1e-9);
        assert_eq!(points_bonus(5000), MAX_POINTS_BONUS);
        assert_eq!(points_bonus(-5), 0.0);
    }

    #[test]
    fn a_second_outlet_beats_any_number_of_points() {
        let viral = hn_only("viral", 3000);
        let covered = story(
            "covered",
            2,
            None,
            vec![src("verge", FeedKind::Press, "The Verge", SourceKind::News), src("ars", FeedKind::Press, "Ars Technica", SourceKind::News)],
        );
        assert!(score(&covered, now()) > score(&viral, now()));
    }

    #[test]
    fn kinds_and_official_presence_count() {
        let s = story(
            "s",
            0,
            None,
            vec![
                src("openai", FeedKind::Lab, "OpenAI", SourceKind::OfficialLab),
                src("verge", FeedKind::Press, "The Verge", SourceKind::News),
                src("hn", FeedKind::Aggregator, "Hacker News", SourceKind::Aggregator),
            ],
        );
        let sig = signals(&s, now());
        assert_eq!((sig.outlets, sig.kinds, sig.feeds), (2, 2, 3));
        assert!(sig.official && !sig.aggregator_only);
        let expected = W_OUTLET + W_KIND + 2.0 * W_FEED + W_OFFICIAL + W_RECENT;
        assert!((score(&s, now()) - expected).abs() < 1e-6);
    }

    #[test]
    fn same_org_from_two_feeds_is_one_outlet() {
        let s = story(
            "s",
            1,
            None,
            vec![src("verge", FeedKind::Press, "The Verge", SourceKind::News), src("hn", FeedKind::Aggregator, "The Verge", SourceKind::News)],
        );
        assert_eq!(signals(&s, now()).outlets, 1);
    }

    #[test]
    fn recency_decays() {
        let fresh = press("a", "verge", "The Verge");
        let old = story("b", 36, None, vec![src("verge", FeedKind::Press, "The Verge", SourceKind::News)]);
        assert!(score(&fresh, now()) > score(&old, now()));
        let ranked = rank(vec![old.clone(), fresh.clone()], now());
        assert_eq!(ranked[0].cluster_id, "a");
    }

    #[test]
    fn select_caps_aggregator_only_stories() {
        let stories: Vec<NewsStory> = (0..6).map(|i| hn_only(&i.to_string(), 900)).collect();
        let picked = select(&stories, now(), 8);
        assert_eq!(picked.len(), MAX_AGGREGATOR_ONLY);
    }

    #[test]
    fn select_caps_stories_per_primary_feed_and_mixes_kinds() {
        let mut stories: Vec<NewsStory> = (0..4).map(|i| press(&format!("v{i}"), "verge", "The Verge")).collect();
        stories.push(story("lab", 6, None, vec![src("openai", FeedKind::Lab, "OpenAI", SourceKind::OfficialLab)]));
        stories.push(story("paper", 6, None, vec![src("arxiv", FeedKind::Research, "arXiv", SourceKind::ResearchVenue)]));
        let picked = select(&stories, now(), 5);
        let verge = picked.iter().filter(|s| s.sources[0].source_id == "verge").count();
        assert_eq!(verge, MAX_PER_FEED);
        assert!(picked.iter().any(|s| s.cluster_id == "lab"));
        assert!(picked.iter().any(|s| s.cluster_id == "paper"));
        assert_eq!(picked.len(), 4, "only two Verge stories fit, plus the lab post and the paper");
    }

    #[test]
    fn select_keeps_best_first_and_respects_max() {
        let big = story(
            "big",
            3,
            None,
            vec![
                src("openai", FeedKind::Lab, "OpenAI", SourceKind::OfficialLab),
                src("verge", FeedKind::Press, "The Verge", SourceKind::News),
                src("ars", FeedKind::Press, "Ars Technica", SourceKind::News),
            ],
        );
        let stories = vec![hn_only("h", 500), press("p", "wired", "Wired"), big];
        let picked = select(&stories, now(), 2);
        assert_eq!(picked.len(), 2);
        assert_eq!(picked[0].cluster_id, "big");
        assert!(select(&stories, now(), 0).is_empty());
    }
}
