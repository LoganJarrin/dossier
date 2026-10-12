//! Subscribe, refresh and remove iCal feeds. The secret address is read from
//! the keychain only for the fetch and never leaves this module.

use chrono::{Duration, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use reqwest::Url;

use super::{fetch, map, url};
use crate::modules::integrations::calendars::subscriptions::{self as store, IcsCalendar};
use crate::modules::integrations::calendars::{self, color_for, Source, ICS_ACCOUNT};
use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::secrets;
use crate::modules::integrations::accounts::store as accounts;
use crate::core::text::truncate_chars;
use crate::core::time::fmt_utc;
use crate::modules::integrations::school;

/// Two weeks back (recently due assignments stay visible), a term ahead.
pub const BEHIND_DAYS: i64 = 14;
pub const AHEAD_DAYS: i64 = 120;
pub const MAX_NAME_CHARS: usize = 120;

pub fn secret_name(id: &str) -> String {
    format!("integrations.ics.{id}")
}

/// A display name from the user, else the feed's, else the host.
pub fn clean_name(given: Option<&str>, from_feed: Option<String>, host: &str) -> String {
    let given = given
        .map(|g| g.chars().filter(|c| !c.is_control()).collect::<String>())
        .map(|g| truncate_chars(g.trim(), MAX_NAME_CHARS))
        .filter(|g| !g.is_empty());
    given.or(from_feed).unwrap_or_else(|| host.to_string())
}

fn midnight_utc(day: NaiveDate, tz: Tz) -> String {
    let local = day.and_time(NaiveTime::MIN);
    tz.from_local_datetime(&local)
        .earliest()
        .or_else(|| tz.from_local_datetime(&(local + Duration::hours(1))).earliest())
        .map(|t| fmt_utc(t.with_timezone(&Utc)))
        .unwrap_or_else(|| fmt_utc(Utc.from_utc_datetime(&local)))
}

/// Parse `text` in the school timezone and replace the subscription's events in
/// the window. Series that began before the window (a yearly holiday first
/// entered in 2019) are expanded into it. Returns how many events it stored.
pub fn store_feed(c: &mut rusqlite::Connection, id: &str, text: &str) -> AppResult<usize> {
    store_feed_changed(c, id, text).map(|(n, _)| n)
}

/// `store_feed`, also saying whether the subscription's events or its error changed.
pub fn store_feed_changed(c: &mut rusqlite::Connection, id: &str, text: &str) -> AppResult<(usize, bool)> {
    let tz = school::context(c).timezone;
    let today = Utc::now().with_timezone(&tz).date_naive();
    let (from, to) = (today - Duration::days(BEHIND_DAYS), today + Duration::days(AHEAD_DAYS));
    let events = super::parse::parse_events(text, tz, from, to);
    let rows = map::rows_in_window(&events, id, tz, from, to);
    let (min, max) = (midnight_utc(from, tz), midnight_utc(to + Duration::days(1), tz));
    let Some(changed) = calendars::store::replace_events_diff(c, Source::Ics, ICS_ACCOUNT, id, (&min, &max), &rows)? else {
        return Ok((0, false));
    };
    let cleared = store::clear_error_changed(c, id)?;
    Ok((rows.len(), changed || cleared))
}

async fn load_url(id: &str) -> AppResult<Url> {
    let name = secret_name(id);
    let saved = tokio::task::spawn_blocking(move || secrets::get(&name)).await??;
    let raw = saved.ok_or_else(|| {
        AppError::External("The saved address for this calendar is missing from the keychain. Remove it and subscribe again.".into())
    })?;
    url::normalise_url(&raw)
}

/// Fetch one subscription and store it; a failure is noted on its row.
pub async fn sync_one(db: &Db, id: &str) -> AppResult<()> {
    sync_one_changed(db, id).await.map(|_| ())
}

/// `sync_one`, saying whether the stored events (or a cleared error) changed.
pub async fn sync_one_changed(db: &Db, id: &str) -> AppResult<bool> {
    let res = async {
        let feed = load_url(id).await?;
        let text = fetch::fetch_text(&feed).await?;
        let i = id.to_string();
        db.call(move |c| store_feed_changed(c, &i, &text)).await.map(|(_, changed)| changed)
    }
    .await;
    if let Err(e) = &res {
        let (i, msg) = (id.to_string(), e.to_string());
        db.call(move |c| store::record_failure(c, &i, &msg)).await?;
    }
    res
}

/// Refresh every subscription (the 30-minute job).
pub async fn sync_all(db: &Db) -> AppResult<()> {
    sync_all_changed(db).await.map(|_| ())
}

/// `sync_all`, saying whether any subscription's stored events changed.
pub async fn sync_all_changed(db: &Db) -> AppResult<bool> {
    let cals = db.call(|c| store::list(c)).await?;
    let mut errors = Vec::new();
    let mut changed = false;
    for cal in cals {
        match sync_one_changed(db, &cal.id).await {
            Ok(c) => changed |= c,
            Err(e) => errors.push(format!("{}: {e}", cal.name)),
        }
    }
    if errors.is_empty() {
        Ok(changed)
    } else {
        Err(AppError::External(errors.join(" · ")))
    }
}

/// Validate, fetch once (so a wrong link fails before anything is saved),
/// then save the address in the keychain and the calendar in the database.
pub async fn subscribe(db: &Db, address: &str, name: Option<String>) -> AppResult<IcsCalendar> {
    let feed = url::normalise_url(address)?;
    let host = url::display_host(&feed);
    let text = fetch::fetch_text(&feed).await?;
    let id = uuid::Uuid::new_v4().simple().to_string();
    let display = clean_name(name.as_deref(), map::calendar_name(&text), &host);

    let (secret, value) = (secret_name(&id), feed.to_string());
    tokio::task::spawn_blocking(move || secrets::set(&secret, &value)).await??;

    let i = id.clone();
    let saved = db
        .call(move |c| {
            let color = color_for(store::list(c)?.len() + accounts::list_accounts(c)?.len());
            store::insert(c, &i, &display, &host, color)?;
            store_feed(c, &i, &text)?;
            store::get(c, &i)?.ok_or_else(|| AppError::not_found("calendar subscription"))
        })
        .await;
    if saved.is_err() {
        // Do not leave an orphaned secret behind.
        let secret = secret_name(&id);
        if let Err(e) = tokio::task::spawn_blocking(move || secrets::delete(&secret)).await? {
            log::warn!("ics: could not remove the keychain entry after a failed subscribe: {e}");
        }
    }
    saved
}

/// Forget the address and the events. A school calendar pointing here falls
/// back to the imported file on its own (Study only uses calendars that exist).
pub async fn unsubscribe(db: &Db, id: &str) -> AppResult<()> {
    // Row first: if the keychain step fails, the subscription is still gone
    // instead of lingering with no address.
    let i = id.to_string();
    db.call(move |c| store::delete(c, &i)).await?;
    let secret = secret_name(id);
    if let Err(e) = tokio::task::spawn_blocking(move || secrets::delete(&secret)).await? {
        log::warn!("ics: the subscription is removed, but its address stays in the keychain: {e}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_prefer_the_user_then_the_feed_then_the_host() {
        assert_eq!(clean_name(Some("  School \u{7} "), Some("Feed".into()), "h.org"), "School");
        assert_eq!(clean_name(Some("   "), Some("Feed".into()), "h.org"), "Feed");
        assert_eq!(clean_name(None, None, "h.org"), "h.org");
        assert!(clean_name(Some(&"x".repeat(500)), None, "h").chars().count() <= MAX_NAME_CHARS);
    }

    #[test]
    fn secret_names_follow_the_convention() {
        assert_eq!(secret_name("abc"), "integrations.ics.abc");
    }

    #[test]
    fn storing_a_feed_fills_the_window() {
        let db = Db::open_in_memory().unwrap();
        db.migrate(crate::modules::MIGRATIONS)
            .unwrap();
        db.with(|c| {
            store::insert(c, "s1", "Timetable", "example.org", "#22d3ee")?;
            let today = Utc::now().date_naive().format("%Y%m%d").to_string();
            let text = format!(
                "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTART;VALUE=DATE:{today}\r\nSUMMARY:Assembly\r\nEND:VEVENT\r\n\
                 BEGIN:VEVENT\r\nUID:b\r\nDTSTART;VALUE=DATE:20000101\r\nSUMMARY:Long ago\r\nEND:VEVENT\r\n\
                 BEGIN:VEVENT\r\nUID:c\r\nDTSTART;VALUE=DATE:20000101\r\nRRULE:FREQ=DAILY\r\nSUMMARY:Every day\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
            );
            // Assembly, plus every day of the window from a series begun in 2000.
            let window_days = (BEHIND_DAYS + AHEAD_DAYS + 1) as usize;
            assert_eq!(store_feed(c, "s1", &text)?, 1 + window_days);
            let cal = store::get(c, "s1")?.unwrap();
            assert_eq!(cal.event_count as usize, 1 + window_days);
            assert!(cal.synced_at.is_some() && cal.last_error.is_none());
            assert_eq!(store_feed_changed(c, "s1", &text)?, (1 + window_days, false), "the same feed again changes nothing");
            store::record_failure(c, "s1", "boom")?;
            assert!(store_feed_changed(c, "s1", &text)?.1, "clearing the error is a change");
            Ok(())
        })
        .unwrap();
    }
}
