//! ⌘K search over calendar events (visible calendars only), stored mail of
//! accounts with mail on, and AI news items.

use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection};

use super::calendars::store as calendars;
use super::google::gmail::thread_link;
use crate::core::error::AppResult;
use crate::core::search::{body_snippet, gather, rank_sql, short, Pattern, SearchItem, RANK_BODY};
use crate::core::time::fmt_utc;

/// Calendar search looks this far either side of now.
const EVENT_WINDOW_DAYS: i64 = 60;

fn events(c: &Connection, p: &Pattern, cap: i64, now: DateTime<Utc>) -> AppResult<Vec<SearchItem>> {
    let from = fmt_utc(now - Duration::days(EVENT_WINDOW_DAYS));
    let to = fmt_utc(now + Duration::days(EVENT_WINDOW_DAYS));
    let found = calendars::search_events(c, p, (&from, &to), &fmt_utc(now), cap)?;
    Ok(found
        .into_iter()
        .map(|e| {
            let r = e.row;
            let mut it = SearchItem::new("calendar", "event", r.key(), short(&r.title), &p.exact);
            let location = r.location.filter(|l| !l.trim().is_empty());
            if it.rank == RANK_BODY {
                it.snippet = location.as_deref().map(|l| body_snippet(l, &p.exact)).unwrap_or_default();
            }
            it.subtitle = location.unwrap_or(e.calendar_name);
            it.date = Some(if r.all_day { r.start_day.unwrap_or(r.start_at) } else { r.start_at });
            it.route = "/calendar".into();
            it.href = r.html_link;
            it
        })
        .collect())
}

fn mail(c: &Connection, p: &Pattern, cap: i64) -> AppResult<Vec<SearchItem>> {
    let sql = format!(
        // Only mail of connected accounts with mail on, as the Mail page shows.
        "SELECT m.account, m.id, m.thread_id, m.from_name, m.from_addr, m.subject, m.snippet, m.date, {} AS rk
         FROM integrations_mail m JOIN integrations_google_accounts a ON a.email = m.account AND a.mail_enabled = 1
         WHERE m.subject LIKE ?3 ESCAPE '\\' OR m.from_name LIKE ?3 ESCAPE '\\'
            OR m.from_addr LIKE ?3 ESCAPE '\\' OR m.snippet LIKE ?3 ESCAPE '\\'
         ORDER BY rk, m.date DESC LIMIT ?4",
        rank_sql("subject")
    );
    let mut st = c.prepare_cached(&sql)?;
    let rows = st.query_map(params![p.exact, p.prefix, p.contains, cap], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, String>(6)?,
            r.get::<_, String>(7)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (account, id, thread, from_name, from_addr, subject, body, date) = row?;
        let title = if subject.trim().is_empty() { "(no subject)".to_string() } else { short(&subject) };
        let mut it = SearchItem::new("mail", "mail", format!("{account}:{id}"), title, &p.exact);
        it.subtitle = if from_name.trim().is_empty() { from_addr } else { from_name };
        it.snippet = body_snippet(&body, &p.exact);
        it.date = Some(date);
        it.route = "/mail".into();
        it.href = Some(thread_link(&account, &thread));
        out.push(it);
    }
    Ok(out)
}

fn news(c: &Connection, p: &Pattern, cap: i64) -> AppResult<Vec<SearchItem>> {
    let sql = format!(
        "SELECT url, title, source_name, published, COALESCE(summary, ''), {} AS rk
         FROM integrations_news_items
         WHERE title LIKE ?3 ESCAPE '\\' OR summary LIKE ?3 ESCAPE '\\'
         ORDER BY rk, published DESC LIMIT ?4",
        rank_sql("title")
    );
    let mut st = c.prepare_cached(&sql)?;
    let rows = st.query_map(params![p.exact, p.prefix, p.contains, cap], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (url, title, source, published, summary) = row?;
        let mut it = SearchItem::new("news", "news", url.clone(), short(&title), &p.exact);
        it.subtitle = source;
        it.snippet = body_snippet(&summary, &p.exact);
        it.date = Some(published);
        it.route = "/news".into();
        it.href = Some(url);
        out.push(it);
    }
    Ok(out)
}

/// Events within two months of `now`, mail and news matching `p`, at most `cap` of each.
pub fn search(c: &Connection, p: &Pattern, cap: i64, now: DateTime<Utc>) -> AppResult<Vec<SearchItem>> {
    let mut out = Vec::new();
    gather(&mut out, "calendar", events(c, p, cap, now));
    gather(&mut out, "mail", mail(c, p, cap));
    gather(&mut out, "news", news(c, p, cap));
    Ok(out)
}
