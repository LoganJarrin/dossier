//! Append-only migrations for the integrations module.

use crate::core::db::Migration;

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        name: "integrations_001_init",
        sql: "CREATE TABLE integrations_google_accounts (
            email TEXT PRIMARY KEY,
            color TEXT NOT NULL DEFAULT '#4f8ff7',
            calendar_enabled INTEGER NOT NULL DEFAULT 1,
            mail_enabled INTEGER NOT NULL DEFAULT 1,
            mail_ai_enabled INTEGER NOT NULL DEFAULT 0,
            last_error TEXT,
            created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
          );
          CREATE TABLE integrations_calendars (
            account TEXT NOT NULL REFERENCES integrations_google_accounts(email) ON DELETE CASCADE,
            calendar_id TEXT NOT NULL,
            name TEXT NOT NULL,
            color TEXT,
            is_primary INTEGER NOT NULL DEFAULT 0,
            visible INTEGER NOT NULL DEFAULT 1,
            PRIMARY KEY (account, calendar_id)
          );
          -- start_at/end_at: RFC 3339 UTC. All-day events also carry local days (end exclusive).
          CREATE TABLE integrations_events (
            source TEXT NOT NULL CHECK (source IN ('google','calcom')),
            account TEXT NOT NULL,
            calendar_id TEXT NOT NULL,
            event_id TEXT NOT NULL,
            title TEXT NOT NULL,
            start_at TEXT NOT NULL,
            end_at TEXT NOT NULL,
            all_day INTEGER NOT NULL DEFAULT 0,
            start_day TEXT,
            end_day TEXT,
            location TEXT,
            meet_link TEXT,
            attendees INTEGER NOT NULL DEFAULT 0,
            status TEXT NOT NULL DEFAULT 'confirmed',
            html_link TEXT,
            event_type TEXT,
            updated TEXT,
            PRIMARY KEY (source, account, calendar_id, event_id)
          );
          CREATE INDEX integrations_events_start ON integrations_events(start_at);
          CREATE TABLE integrations_mail (
            id TEXT NOT NULL,
            account TEXT NOT NULL,
            thread_id TEXT NOT NULL,
            from_name TEXT NOT NULL,
            from_addr TEXT NOT NULL,
            subject TEXT NOT NULL,
            snippet TEXT NOT NULL,
            date TEXT NOT NULL,
            is_newsletter INTEGER NOT NULL DEFAULT 0,
            labels TEXT NOT NULL DEFAULT '[]',
            fetched_at TEXT NOT NULL,
            PRIMARY KEY (account, id)
          );
          CREATE INDEX integrations_mail_date ON integrations_mail(date);
          CREATE TABLE integrations_digests (
            kind TEXT NOT NULL CHECK (kind IN ('mail','news')),
            day TEXT NOT NULL,
            json TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
            PRIMARY KEY (kind, day)
          );
          CREATE TABLE integrations_news_sources (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            url TEXT NOT NULL UNIQUE,
            kind TEXT NOT NULL CHECK (kind IN ('lab','press','research','commentary','aggregator')),
            format TEXT NOT NULL DEFAULT 'feed' CHECK (format IN ('feed','hn')),
            enabled INTEGER NOT NULL DEFAULT 1,
            builtin INTEGER NOT NULL DEFAULT 0,
            etag TEXT,
            last_modified TEXT,
            last_fetched TEXT,
            last_error TEXT
          );
          CREATE TABLE integrations_news_items (
            url TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            source_id TEXT NOT NULL,
            source_name TEXT NOT NULL,
            published TEXT NOT NULL,
            summary TEXT,
            points INTEGER,
            cluster_id TEXT NOT NULL,
            fetched_at TEXT NOT NULL
          );
          CREATE INDEX integrations_news_items_published ON integrations_news_items(published);
          CREATE INDEX integrations_news_items_cluster ON integrations_news_items(cluster_id);
          INSERT INTO integrations_news_sources (id, name, url, kind, format, enabled, builtin) VALUES
            ('openai','OpenAI','https://openai.com/news/rss.xml','lab','feed',1,1),
            ('anthropic','Anthropic (community mirror)','https://raw.githubusercontent.com/Olshansk/rss-feeds/main/feeds/feed_anthropic_news.xml','lab','feed',1,1),
            ('deepmind','Google DeepMind','https://deepmind.google/blog/rss.xml','lab','feed',1,1),
            ('google-ai','Google AI blog','https://blog.google/technology/ai/rss/','lab','feed',1,1),
            ('google-research','Google Research','https://research.google/blog/rss/','lab','feed',1,1),
            ('meta-ai','Meta AI research','https://engineering.fb.com/category/ai-research/feed/','lab','feed',1,1),
            ('huggingface','Hugging Face','https://huggingface.co/blog/feed.xml','lab','feed',1,1),
            ('mistral','Mistral AI','https://mistral.ai/rss.xml','lab','feed',1,1),
            ('techcrunch','TechCrunch','https://techcrunch.com/category/artificial-intelligence/feed/','press','feed',1,1),
            ('verge','The Verge','https://www.theverge.com/rss/ai-artificial-intelligence/index.xml','press','feed',1,1),
            ('mit-tr','MIT Technology Review','https://www.technologyreview.com/topic/artificial-intelligence/feed','press','feed',1,1),
            ('ars','Ars Technica','https://arstechnica.com/ai/feed/','press','feed',1,1),
            ('mit-news','MIT News','https://news.mit.edu/rss/topic/artificial-intelligence2','research','feed',1,1),
            ('simonw','Simon Willison','https://simonwillison.net/atom/everything/','commentary','feed',1,1),
            ('arxiv-ai','arXiv cs.AI','https://rss.arxiv.org/rss/cs.AI','research','feed',0,1),
            ('arxiv-cl','arXiv cs.CL','https://rss.arxiv.org/atom/cs.CL','research','feed',0,1),
            ('hn','Hacker News (100+ points)','https://hn.algolia.com/api/v1/search_by_date?query=AI&tags=story&numericFilters=points%3E100','aggregator','hn',1,1);",
    },
    // The window the last successful sync covered (RFC 3339 UTC), so readers
    // such as Study's school calendar can say how far ahead the data goes.
    Migration {
        name: "integrations_002_calendar_sync_window",
        sql: "ALTER TABLE integrations_calendars ADD COLUMN synced_at TEXT;
              ALTER TABLE integrations_calendars ADD COLUMN synced_from TEXT;
              ALTER TABLE integrations_calendars ADD COLUMN synced_to TEXT;",
    },
    Migration {
        name: "integrations_003_account_needs_reauth",
        // Set only when Google rejects the refresh token or it is missing from the
        // keychain; transient failures keep last_error but leave this at 0.
        sql: "ALTER TABLE integrations_google_accounts ADD COLUMN needs_reauth INTEGER NOT NULL DEFAULT 0;",
    },
    Migration {
        name: "integrations_004_granted_scopes",
        // Space-separated scopes from the token response at sign-in. NULL means
        // the account was connected before scopes were recorded, so it holds
        // only the original read-only set (see google::scopes::LEGACY).
        sql: "ALTER TABLE integrations_google_accounts ADD COLUMN granted_scopes TEXT;",
    },
    Migration { name: "integrations_005_ics_calendars", sql: ICS_005 },
    Migration { name: "integrations_006_mail_folders", sql: super::mail::schema::MAIL_FOLDERS_006 },
    Migration { name: "integrations_007_news_article_text", sql: NEWS_ARTICLE_007 },
    Migration { name: "integrations_008_news_more_sources", sql: NEWS_SOURCES_008 },
    Migration { name: "integrations_009_news_research", sql: NEWS_RESEARCH_009 },
    Migration { name: "integrations_010_news_wsj", sql: NEWS_WSJ_010 },
    Migration { name: "integrations_011_news_drop_paywalled", sql: NEWS_DROP_PAYWALLED_011 },
    Migration { name: "integrations_012_appstore_apps", sql: APPSTORE_012 },
    Migration {
        // When the account last signed in, so a sync that started with the
        // old token can't mark a freshly reconnected account as needing it again.
        name: "integrations_013_account_connected_at",
        sql: "ALTER TABLE integrations_google_accounts ADD COLUMN connected_at TEXT;",
    },
    Migration {
        // App Store notices waiting to be shown. A change found during quiet
        // hours stays here (delivered_at NULL) until they end.
        name: "integrations_014_appstore_notices",
        sql: "CREATE TABLE integrations_appstore_notices (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                body TEXT NOT NULL,
                created_at TEXT NOT NULL,
                delivered_at TEXT
              );",
    },
];

/// The latest App Store Connect snapshot per app (`appstore::model::AppSnapshot`
/// as JSON), compared with the next check to notify on state changes. The API
/// key itself lives only in the keychain.
const APPSTORE_012: &str = "
CREATE TABLE integrations_appstore_apps (
  app_id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  json TEXT NOT NULL,
  checked_at TEXT NOT NULL
);
";

/// The owner wants no paywalled sources: the Wall Street Journal, The New
/// York Times and the Financial Times go, with their stored items.
const NEWS_DROP_PAYWALLED_011: &str = "
DELETE FROM integrations_news_items WHERE source_id IN ('wsj-tech', 'nyt-ai', 'ft-ai');
DELETE FROM integrations_news_sources WHERE id IN ('wsj-tech', 'nyt-ai', 'ft-ai');
";

/// The Wall Street Journal's technology feed, filtered to AI stories.
const NEWS_WSJ_010: &str = "
INSERT OR IGNORE INTO integrations_news_sources (id, name, url, kind, format, enabled, builtin) VALUES
  ('wsj-tech','The Wall Street Journal (AI stories)','https://feeds.content.dowjones.io/public/rss/RSSWSJD','press','feed',1,1);
";

/// More kinds of source so Hacker News is not what decides the briefing:
/// independent press, analysts' newsletters, more first-party channels and two
/// aggregators that link out (Techmeme, Lobsters), all checked to serve
/// recent entries. Techmeme and 404 Media cover all of tech and are narrowed
/// to AI items (see `news::aggregators::AI_FILTERED_SOURCES`).
const NEWS_SOURCES_008: &str = "
INSERT OR IGNORE INTO integrations_news_sources (id, name, url, kind, format, enabled, builtin) VALUES
  ('wired-ai','Wired AI','https://www.wired.com/feed/tag/ai/latest/rss','press','feed',1,1),
  ('ieee-ai','IEEE Spectrum AI','https://spectrum.ieee.org/feeds/topic/artificial-intelligence.rss','press','feed',1,1),
  ('decoder','The Decoder','https://the-decoder.com/feed/','press','feed',1,1),
  ('guardian-ai','The Guardian AI','https://www.theguardian.com/technology/artificialintelligenceai/rss','press','feed',1,1),
  ('nyt-ai','The New York Times AI','https://www.nytimes.com/svc/collections/v1/publish/https://www.nytimes.com/spotlight/artificial-intelligence/rss.xml','press','feed',1,1),
  ('ft-ai','Financial Times AI','https://www.ft.com/artificial-intelligence?format=rss','press','feed',1,1),
  ('404media','404 Media (AI stories)','https://www.404media.co/rss/','press','feed',1,1),
  ('import-ai','Import AI (Jack Clark)','https://importai.substack.com/feed','commentary','feed',1,1),
  ('interconnects','Interconnects (Nathan Lambert)','https://www.interconnects.ai/feed','commentary','feed',1,1),
  ('latent-space','Latent Space','https://www.latent.space/feed','commentary','feed',1,1),
  ('semianalysis','SemiAnalysis','https://newsletter.semianalysis.com/feed','commentary','feed',1,1),
  ('nvidia','NVIDIA blog','https://blogs.nvidia.com/feed/','lab','feed',1,1),
  ('apple-ml','Apple Machine Learning Research','https://machinelearning.apple.com/rss.xml','lab','feed',1,1),
  ('github-ai','GitHub blog (AI & ML)','https://github.blog/ai-and-ml/feed/','lab','feed',1,1),
  ('techmeme','Techmeme (AI stories)','https://www.techmeme.com/feed.xml','aggregator','feed',1,1),
  ('lobsters-ai','Lobsters (ai tag)','https://lobste.rs/t/ai.rss','aggregator','feed',1,1);
";

/// On-demand research on one story, cached per cluster so reopening it is
/// instant; "Refresh" overwrites the row.
const NEWS_RESEARCH_009: &str = "
CREATE TABLE integrations_news_research (
  cluster_id TEXT PRIMARY KEY,
  json TEXT NOT NULL,
  generated_at TEXT NOT NULL
);
";

/// Readable text of linked articles, fetched only for briefing stories whose
/// feed excerpt is thin, cached per normalised URL (a failed fetch is cached
/// too, with `error`, so it is not retried on every briefing). Items also keep
/// the aggregator thread (HN) separately from the story they link to.
const NEWS_ARTICLE_007: &str = "
CREATE TABLE integrations_news_articles (
  url TEXT PRIMARY KEY,
  text TEXT,
  error TEXT,
  fetched_at TEXT NOT NULL
);
ALTER TABLE integrations_news_items ADD COLUMN discussion_url TEXT;
";

/// Calendars subscribed by secret iCal address (the URL itself lives in the
/// keychain as `integrations.ics.<id>`). Their events go into
/// `integrations_events` with source 'ics' and account 'ics', so the events
/// table is rebuilt to widen its source CHECK (SQLite cannot alter a CHECK).
const ICS_005: &str = "
CREATE TABLE integrations_ics_calendars (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  -- The address's host only (e.g. calendar.google.com), safe to show.
  host TEXT NOT NULL DEFAULT '',
  color TEXT,
  visible INTEGER NOT NULL DEFAULT 1,
  last_error TEXT,
  synced_at TEXT,
  synced_from TEXT,
  synced_to TEXT,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TABLE integrations_events_v2 (
  source TEXT NOT NULL CHECK (source IN ('google','calcom','ics')),
  account TEXT NOT NULL,
  calendar_id TEXT NOT NULL,
  event_id TEXT NOT NULL,
  title TEXT NOT NULL,
  start_at TEXT NOT NULL,
  end_at TEXT NOT NULL,
  all_day INTEGER NOT NULL DEFAULT 0,
  start_day TEXT,
  end_day TEXT,
  location TEXT,
  meet_link TEXT,
  attendees INTEGER NOT NULL DEFAULT 0,
  status TEXT NOT NULL DEFAULT 'confirmed',
  html_link TEXT,
  event_type TEXT,
  updated TEXT,
  PRIMARY KEY (source, account, calendar_id, event_id)
);
INSERT INTO integrations_events_v2(source, account, calendar_id, event_id, title, start_at, end_at, all_day,
  start_day, end_day, location, meet_link, attendees, status, html_link, event_type, updated)
SELECT source, account, calendar_id, event_id, title, start_at, end_at, all_day,
  start_day, end_day, location, meet_link, attendees, status, html_link, event_type, updated
FROM integrations_events;
DROP TABLE integrations_events;
ALTER TABLE integrations_events_v2 RENAME TO integrations_events;
CREATE INDEX integrations_events_start ON integrations_events(start_at);
";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::Db;

    #[test]
    fn migration_applies_and_seeds_sources() {
        let db = crate::modules::test_db();
        let n: i64 = db
            .with(|c| Ok(c.query_row("SELECT COUNT(*) FROM integrations_news_sources", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(n, 31);
    }

    #[test]
    fn events_rebuild_keeps_rows_and_accepts_ics() {
        let db = Db::open_in_memory().unwrap();
        let (before, after) = MIGRATIONS.split_at(3);
        db.migrate(&[before]).unwrap();
        db.with(|c| {
            c.execute_batch(
                "INSERT INTO integrations_google_accounts(email) VALUES ('a@x.com');
                 INSERT INTO integrations_events(source, account, calendar_id, event_id, title, start_at, end_at)
                 VALUES ('google', 'a@x.com', 'p', 'e1', 'Kept', '2026-10-06T10:00:00Z', '2026-10-06T11:00:00Z');",
            )?;
            Ok(())
        })
        .unwrap();
        db.migrate(&[after]).unwrap();
        db.with(|c| {
            let title: String = c.query_row("SELECT title FROM integrations_events WHERE event_id = 'e1'", [], |r| r.get(0))?;
            assert_eq!(title, "Kept");
            c.execute(
                "INSERT INTO integrations_events(source, account, calendar_id, event_id, title, start_at, end_at)
                 VALUES ('ics', 'ics', 'feed', 'x', 'Class', '2026-10-06T10:00:00Z', '2026-10-06T11:00:00Z')",
                [],
            )?;
            let bad = c.execute(
                "INSERT INTO integrations_events(source, account, calendar_id, event_id, title, start_at, end_at)
                 VALUES ('other', 'x', 'y', 'z', 't', 's', 'e')",
                [],
            );
            assert!(bad.is_err(), "unknown sources are still rejected");
            let scopes: Option<String> =
                c.query_row("SELECT granted_scopes FROM integrations_google_accounts WHERE email = 'a@x.com'", [], |r| r.get(0))?;
            assert!(scopes.is_none(), "accounts from before the change have no recorded scopes");
            Ok(())
        })
        .unwrap();
    }
}
