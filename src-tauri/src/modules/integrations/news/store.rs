//! SQLite access for news sources and items, plus ingestion with clustering.

use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension};

use super::cluster::{find_cluster, normalize_url, trigrams, Candidate};
use super::feeds::{NewsSource, RawItem};
use super::registry::FeedKind;
pub use super::stories::{cluster_for_url, primary_source, stories, NewsStory};
use crate::core::error::{AppError, AppResult};
use crate::core::time::{fmt_utc, now_utc};

const SOURCE_COLS: &str = "id, name, url, kind, format, enabled, builtin, etag, last_modified, last_fetched, last_error";

fn source_from_row(r: &rusqlite::Row) -> rusqlite::Result<NewsSource> {
    Ok(NewsSource {
        id: r.get(0)?,
        name: r.get(1)?,
        url: r.get(2)?,
        kind: r.get(3)?,
        format: r.get(4)?,
        enabled: r.get(5)?,
        builtin: r.get(6)?,
        etag: r.get(7)?,
        last_modified: r.get(8)?,
        last_fetched: r.get(9)?,
        last_error: r.get(10)?,
    })
}

pub fn list_sources(c: &Connection) -> AppResult<Vec<NewsSource>> {
    let mut st = c.prepare(&format!("SELECT {SOURCE_COLS} FROM integrations_news_sources ORDER BY builtin DESC, kind, name"))?;
    let rows = st.query_map([], source_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn set_source_enabled(c: &Connection, id: &str, enabled: bool) -> AppResult<()> {
    let n = c.execute("UPDATE integrations_news_sources SET enabled = ?2 WHERE id = ?1", params![id, enabled])?;
    if n == 0 {
        return Err(AppError::not_found("news source"));
    }
    Ok(())
}

pub fn add_source(c: &Connection, name: &str, url: &str, kind: FeedKind) -> AppResult<NewsSource> {
    let id = format!("custom-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let n = c.execute(
        "INSERT OR IGNORE INTO integrations_news_sources(id, name, url, kind, format, enabled, builtin)
         VALUES (?1, ?2, ?3, ?4, 'feed', 1, 0)",
        params![id, name, url, kind],
    )?;
    if n == 0 {
        return Err(AppError::Conflict("That feed is already in the list.".into()));
    }
    let sql = format!("SELECT {SOURCE_COLS} FROM integrations_news_sources WHERE id = ?1");
    Ok(c.query_row(&sql, [&id], source_from_row)?)
}

pub fn delete_source(c: &mut Connection, id: &str) -> AppResult<()> {
    let builtin: Option<bool> = c
        .query_row("SELECT builtin FROM integrations_news_sources WHERE id = ?1", [id], |r| r.get(0))
        .optional()?;
    match builtin {
        None => return Err(AppError::not_found("news source")),
        Some(true) => return Err(AppError::invalid("Built-in sources can be turned off but not removed.")),
        Some(false) => {}
    }
    let tx = c.transaction()?;
    tx.execute("DELETE FROM integrations_news_items WHERE source_id = ?1", [id])?;
    tx.execute("DELETE FROM integrations_news_sources WHERE id = ?1", [id])?;
    tx.commit()?;
    Ok(())
}

/// Record a fetch of source `id`, saying whether its error changed (appeared, went or reads differently).
pub fn record_fetch_changed(c: &Connection, id: &str, etag: Option<&str>, last_modified: Option<&str>, error: Option<&str>) -> AppResult<bool> {
    let before: Option<String> = c
        .query_row("SELECT last_error FROM integrations_news_sources WHERE id = ?1", [id], |r| r.get::<_, Option<String>>(0))
        .optional()?
        .flatten();
    c.execute(
        "UPDATE integrations_news_sources SET last_fetched = ?2, last_error = ?3,
           etag = COALESCE(?4, etag), last_modified = COALESCE(?5, last_modified)
         WHERE id = ?1",
        params![id, now_utc(), error, etag, last_modified],
    )?;
    Ok(before.as_deref() != error)
}

fn candidates(c: &Connection, now: DateTime<Utc>) -> AppResult<Vec<Candidate>> {
    let since = fmt_utc(now - Duration::hours(96));
    let mut st = c.prepare("SELECT cluster_id, title, published FROM integrations_news_items WHERE published >= ?1")?;
    let rows = st
        .query_map([since], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, title, p)| {
            let published = DateTime::parse_from_rfc3339(&p).ok()?.with_timezone(&Utc);
            Some(Candidate { cluster_id: id, grams: trigrams(&title), published })
        })
        .collect())
}

/// Insert new items (deduped by normalised URL) and assign clusters. Returns
/// how many were new, and whether any stored item changed at all (added,
/// higher points, a discussion link, or pruned for age).
pub fn ingest_changed(c: &mut Connection, src: &NewsSource, items: &[RawItem]) -> AppResult<(usize, bool)> {
    let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM integrations_news_sources WHERE id = ?1)", [&src.id], |r| r.get(0))?;
    if !exists {
        return Ok((0, false)); // the source was deleted while its feed was downloading
    }
    let now = Utc::now();
    let mut existing = candidates(c, now)?;
    let tx = c.transaction()?;
    let (mut added, mut touched) = (0, 0);
    for it in items {
        let Some(url) = normalize_url(&it.url) else { continue };
        let known: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM integrations_news_items WHERE url = ?1)",
            [&url],
            |r| r.get(0),
        )?;
        if known {
            if let Some(p) = it.points {
                touched += tx.execute(
                    "UPDATE integrations_news_items SET points = MAX(COALESCE(points, 0), ?2) WHERE url = ?1 AND points IS NOT MAX(COALESCE(points, 0), ?2)",
                    params![url, p],
                )?;
            }
            if let Some(d) = &it.discussion_url {
                touched += tx.execute(
                    "UPDATE integrations_news_items SET discussion_url = ?2 WHERE url = ?1 AND discussion_url IS NULL",
                    params![url, d],
                )?;
            }
            continue;
        }
        let cluster = find_cluster(&it.title, it.published, &existing)
            .map(str::to_string)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        tx.execute(
            "INSERT INTO integrations_news_items(url, title, source_id, source_name, published, summary, points, cluster_id,
               fetched_at, discussion_url)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                url,
                it.title,
                src.id,
                src.name,
                fmt_utc(it.published),
                it.summary,
                it.points,
                cluster,
                fmt_utc(now),
                it.discussion_url
            ],
        )?;
        existing.push(Candidate { cluster_id: cluster, grams: trigrams(&it.title), published: it.published });
        added += 1;
    }
    touched += tx.execute(
        "DELETE FROM integrations_news_items WHERE published < ?1",
        [fmt_utc(now - Duration::days(30))],
    )?;
    tx.commit()?;
    Ok((added, added > 0 || touched > 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::registry::SourceKind;
    
    

    fn src(c: &Connection, id: &str) -> NewsSource {
        list_sources(c).unwrap().into_iter().find(|s| s.id == id).unwrap()
    }

    fn item(url: &str, title: &str, hours_ago: i64) -> RawItem {
        RawItem {
            url: url.into(),
            title: title.into(),
            published: Utc::now() - Duration::hours(hours_ago),
            summary: None,
            points: None,
            discussion_url: None,
        }
    }

    #[test]
    fn ingest_dedups_and_clusters_across_sources() {
        let db = crate::modules::test_db();
        db.with(|c| {
            let openai = src(c, "openai");
            let verge = src(c, "verge");
            let a = vec![item("https://openai.com/news/gpt-6/?utm_source=rss", "OpenAI introduces GPT-6 reasoning model", 2)];
            assert_eq!(ingest_changed(c, &openai, &a)?, (1, true));
            assert_eq!(ingest_changed(c, &openai, &[item("https://www.openai.com/news/gpt-6", "dup", 2)])?, (0, false));
            let b = vec![
                item("https://theverge.com/ai/gpt-6", "OpenAI introduces GPT-6 reasoning model today", 1),
                item("https://theverge.com/ai/other", "Robotics startup raises money", 1),
            ];
            assert_eq!(ingest_changed(c, &verge, &b)?, (2, true));
            let since = fmt_utc(Utc::now() - Duration::hours(36));
            let s = stories(c, &since)?;
            assert_eq!(s.len(), 2);
            assert_eq!(s[0].source_count, 2);
            assert_eq!(s[0].sources[0].kind, FeedKind::Lab);
            assert_eq!(s[0].url, "https://openai.com/news/gpt-6");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn hn_links_resolve_to_the_target_with_hn_as_discussion() {
        let db = crate::modules::test_db();
        db.with(|c| {
            let hn = src(c, "hn");
            let mut it = item("https://ai.meta.com/blog/muse-wonder/", "Muse Wonder", 3);
            it.points = Some(412);
            it.discussion_url = Some("https://news.ycombinator.com/item?id=9".into());
            assert_eq!(ingest_changed(c, &hn, &[it])?, (1, true));
            let since = fmt_utc(Utc::now() - Duration::hours(36));
            let s = stories(c, &since)?;
            let story = &s[0];
            assert_eq!(story.url, "https://ai.meta.com/blog/muse-wonder");
            assert_eq!(story.points, Some(412));
            let source = &story.sources[0];
            assert_eq!(source.org, "Meta");
            assert_eq!(source.source_kind, SourceKind::OfficialLab);
            assert_eq!(source.discussion_url.as_deref(), Some("https://news.ycombinator.com/item?id=9"));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn a_feed_with_nothing_new_changes_nothing() {
        let db = crate::modules::test_db();
        db.with(|c| {
            let hn = src(c, "hn");
            let mut it = item("https://ai.meta.com/blog/muse-wonder", "Muse Wonder", 3);
            it.points = Some(100);
            assert_eq!(ingest_changed(c, &hn, &[it.clone()])?, (1, true));
            assert_eq!(ingest_changed(c, &hn, &[it.clone()])?, (0, false), "same item, same points");
            it.points = Some(90);
            assert_eq!(ingest_changed(c, &hn, &[it.clone()])?, (0, false), "points never go down");
            it.points = Some(150);
            assert_eq!(ingest_changed(c, &hn, &[it.clone()])?, (0, true), "more points");
            it.discussion_url = Some("https://news.ycombinator.com/item?id=9".into());
            assert_eq!(ingest_changed(c, &hn, &[it.clone()])?, (0, true), "a discussion link");
            assert_eq!(ingest_changed(c, &hn, &[it])?, (0, false));
            assert!(!record_fetch_changed(c, "hn", None, None, None)?);
            assert!(record_fetch_changed(c, "hn", None, None, Some("HTTP 500"))?);
            assert!(!record_fetch_changed(c, "hn", None, None, Some("HTTP 500"))?);
            assert!(record_fetch_changed(c, "hn", None, None, None)?);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn known_url_from_hn_keeps_its_discussion_link() {
        let db = crate::modules::test_db();
        db.with(|c| {
            let meta = src(c, "meta-ai");
            let hn = src(c, "hn");
            ingest_changed(c, &meta, &[item("https://ai.meta.com/blog/muse-wonder", "Introducing Muse Wonder", 3)])?;
            let mut again = item("https://ai.meta.com/blog/muse-wonder/", "Muse Wonder", 2);
            again.points = Some(300);
            again.discussion_url = Some("https://news.ycombinator.com/item?id=9".into());
            assert_eq!(ingest_changed(c, &hn, &[again])?, (0, true));
            let s = stories(c, &fmt_utc(Utc::now() - Duration::hours(36)))?;
            assert_eq!(s[0].points, Some(300));
            assert_eq!(s[0].sources[0].discussion_url.as_deref(), Some("https://news.ycombinator.com/item?id=9"));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn primary_source_prefers_the_official_channel() {
        let db = crate::modules::test_db();
        db.with(|c| {
            let verge = src(c, "verge");
            let openai = src(c, "openai");
            ingest_changed(c, &verge, &[item("https://theverge.com/ai/gpt-6", "OpenAI introduces GPT-6 reasoning model today", 3)])?;
            ingest_changed(c, &openai, &[item("https://openai.com/index/gpt-6", "OpenAI introduces GPT-6 reasoning model", 1)])?;
            let s = stories(c, &fmt_utc(Utc::now() - Duration::hours(36)))?;
            assert_eq!(s[0].url, "https://openai.com/index/gpt-6");
            assert_eq!(s[0].title, "OpenAI introduces GPT-6 reasoning model");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn custom_sources_can_be_removed_but_builtins_cannot() {
        let db = crate::modules::test_db();
        db.with(|c| {
            let s = add_source(c, "Mine", "https://example.com/feed.xml", FeedKind::Commentary)?;
            assert_eq!(s.kind, FeedKind::Commentary);
            assert!(add_source(c, "Again", "https://example.com/feed.xml", FeedKind::Press).is_err());
            delete_source(c, &s.id)?;
            assert!(delete_source(c, "openai").is_err());
            Ok(())
        })
        .unwrap();
    }
}
