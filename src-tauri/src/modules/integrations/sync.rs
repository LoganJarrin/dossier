//! Jobs shared by commands and the background scheduler. Each runs under
//! `core::jobs::guarded`, so the same job never overlaps: on-demand callers
//! wait, background ticks skip.

use chrono::{DateTime, Duration, Utc};
use tauri::{AppHandle, Runtime};
use tauri_specta::Event as _;

use super::accounts::{self, record_outcome_changed, AccountJob};
use super::google::{calendar, gmail};
use super::news::{briefing, feeds, store};
use super::calendars::{self, Source, CALCOM_ACCOUNT, CALCOM_CALENDAR_ID};
use crate::core::time::fmt_utc;
use super::digests::{self, Kind};
use super::{calcom, digest, mail, school};
use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};

/// Integrations jobs, in the order Settings lists them.
pub const KINDS: [&str; 7] = ["calendar", "mail", "news", "mail_digest", "news_briefing", "ics", "appstore"];

/// Integrations data changed; `kind` says which: `calendar`, `ics` (iCal
/// subscriptions' events), `mail`, `news`, `appstore` or `accounts`. The UI
/// refreshes only the queries of that kind (`src/modules/integrations/lib/updateKeys.ts`).
#[derive(Debug, Clone, serde::Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "integrations://updated")]
pub struct IntegrationsUpdated {
    pub kind: String,
}

pub fn emit_updated<R: Runtime>(app: &AppHandle<R>, kind: &str) {
    if let Err(e) = (IntegrationsUpdated { kind: kind.to_string() }).emit(app) {
        log::warn!("integrations emit failed: {e}");
    }
}

fn join_errors(errors: Vec<String>) -> AppResult<()> {
    if errors.is_empty() {
        Ok(())
    } else {
        Err(AppError::External(errors.join(" · ")))
    }
}

/// Days ahead and behind to sync every calendar. The school calendar reaches
/// as far ahead as `school::context` asks.
pub const AHEAD_DAYS: i64 = 30;
pub const BEHIND_DAYS: i64 = 7;

/// True when the account's calendars or their events changed.
async fn sync_google_calendar(db: &Db, email: &str, now: DateTime<Utc>) -> AppResult<bool> {
    let token = accounts::token(db, email).await?;
    let cals = calendar::fetch_calendars(&token).await?;
    let e = email.to_string();
    let (targets, mut changed) = db
        .call(move |c| {
            let listed = calendars::store::upsert_google_changed(c, &e, &cals)?;
            let school = school::context(c).calendar;
            let ahead = |x: &calendars::CalendarInfo| match &school {
                Some(s) if s.account == x.account && s.calendar_id == x.calendar_id => Some(s.ahead_days.max(AHEAD_DAYS)),
                _ => x.visible.then_some(AHEAD_DAYS),
            };
            let targets = calendars::store::list_calendars(c)?
                .into_iter()
                .filter(|x| x.account == e)
                .filter_map(|x| ahead(&x).map(|days| (x.calendar_id, days)))
                .collect::<Vec<_>>();
            Ok((targets, listed))
        })
        .await?;
    let min = fmt_utc(now - Duration::days(BEHIND_DAYS));
    for (id, days) in targets {
        let max = fmt_utc(now + Duration::days(days));
        let rows = calendar::fetch_events(&token, email, &id, &min, &max).await?;
        let (e, mn) = (email.to_string(), min.clone());
        let stored = db.call(move |c| calendars::store::replace_events_diff(c, Source::Google, &e, &id, (&mn, &max), &rows)).await?;
        changed |= stored == Some(true);
    }
    Ok(changed)
}

/// True when Cal.com bookings changed (or were cleared with the key).
async fn sync_calcom(db: &Db) -> AppResult<bool> {
    let Some(key) = calcom::api_key().await? else {
        return db.call(|c| calendars::store::clear_source_events(c, Source::Calcom)).await.map(|n| n > 0);
    };
    let after = fmt_utc(Utc::now() - Duration::hours(24));
    let rows = calcom::fetch_upcoming(&key, CALCOM_ACCOUNT, &after).await?;
    db.call(move |c| {
        calendars::store::replace_events_diff(c, Source::Calcom, CALCOM_ACCOUNT, CALCOM_CALENDAR_ID, (&after, "9999-12-31T00:00:00Z"), &rows)
    })
    .await
    .map(|stored| stored == Some(true))
}

/// Google calendars of every enabled account (−7…+30 days, the school
/// calendar further) plus Cal.com.
pub async fn sync_calendars(db: &Db) -> AppResult<()> {
    sync_calendars_changed(db).await.map(|_| ())
}

/// `sync_calendars`, saying whether any calendar or event changed. An error
/// (any account failing) hides the flag; the scheduler tells the UI then anyway.
pub async fn sync_calendars_changed(db: &Db) -> AppResult<bool> {
    let now = Utc::now();
    let accounts = db.call(|c| accounts::store::list_accounts(c)).await?;
    let mut errors = Vec::new();
    let mut changed = false;
    for a in accounts.into_iter().filter(|a| a.calendar_enabled) {
        let started = crate::core::time::now_rfc3339();
        let res = sync_google_calendar(db, &a.email, now).await;
        let cleared = record_outcome_changed(db, &a.email, AccountJob::Calendar, started, &res).await?;
        changed |= res.is_ok() && cleared;
        match res {
            Ok(c) => changed |= c,
            Err(e) => errors.push(format!("{}: {e}", a.email)),
        }
    }
    match sync_calcom(db).await {
        Ok(c) => changed |= c,
        Err(e) => errors.push(format!("Cal.com: {e}")),
    }
    join_errors(errors).map(|_| changed)
}

/// Recent unread mail metadata for every account with mail on.
pub async fn sync_mail(db: &Db) -> AppResult<()> {
    sync_mail_changed(db).await.map(|_| ())
}

/// `sync_mail`, saying whether any account's stored mail changed.
pub async fn sync_mail_changed(db: &Db) -> AppResult<bool> {
    let accounts = db.call(|c| accounts::store::list_accounts(c)).await?;
    let mut errors = Vec::new();
    let mut changed = false;
    for a in accounts.into_iter().filter(|a| a.mail_enabled) {
        let started = crate::core::time::now_rfc3339();
        let res = async {
            let token = accounts::token(db, &a.email).await?;
            let rows = gmail::fetch_recent(&token, &a.email).await?;
            let email = a.email.clone();
            let (filed, changed) = db.call(move |c| mail::store::store_fetched_changed(c, &email, rows)).await?;
            if !filed.is_empty() {
                mail::hooks::fire(&a.email, &filed);
            }
            Ok(changed)
        }
        .await;
        let cleared = record_outcome_changed(db, &a.email, AccountJob::Mail, started, &res).await?;
        changed |= res.is_ok() && cleared;
        match res {
            Ok(c) => changed |= c,
            Err(e) => errors.push(format!("{}: {e}", a.email)),
        }
    }
    join_errors(errors).map(|_| changed)
}

pub async fn generate_mail_digest(db: &Db, day: &str) -> AppResult<digest::MailDigest> {
    if let Err(e) = crate::core::jobs::guarded("mail", crate::core::jobs::Mode::Wait, sync_mail(db)).await {
        log::warn!("mail sync before digest failed: {e}");
    }
    let (mail, ai_accounts) = db
        .call(|c| {
            let ai = accounts::store::list_accounts(c)?
                .into_iter()
                .filter(|a| a.mail_enabled && a.mail_ai_enabled)
                .map(|a| a.email)
                .collect::<Vec<_>>();
            // Only Important and School are summarised.
            Ok((mail::store::digest_mail(c)?, ai))
        })
        .await?;
    let d = digest::build(&mail, &ai_accounts).await;
    let json = serde_json::to_string(&d)?;
    let day = day.to_string();
    db.call(move |c| digests::save(c, Kind::Mail, &day, &json)).await?;
    Ok(d)
}

/// Fetch every enabled source concurrently, then ingest sequentially.
pub async fn refresh_news(db: &Db) -> AppResult<usize> {
    refresh_news_changed(db).await.map(|(added, _)| added)
}

/// `refresh_news`: new items, and whether anything the UI shows changed
/// (items added, updated or pruned, or a source's error).
pub async fn refresh_news_changed(db: &Db) -> AppResult<(usize, bool)> {
    let sources = db.call(|c| store::list_sources(c)).await?;
    let mut set = tokio::task::JoinSet::new();
    for src in sources.into_iter().filter(|s| s.enabled) {
        set.spawn(async move {
            let res = feeds::fetch(&src).await;
            (src, res)
        });
    }
    let (mut added, mut failed, mut total, mut status_changed) = (0, Vec::new(), 0, false);
    while let Some(joined) = set.join_next().await {
        let Ok((src, res)) = joined else { continue };
        total += 1;
        let outcome = db
            .call(move |c| match res {
                Ok(feeds::Fetched::NotModified) => store::record_fetch_changed(c, &src.id, None, None, None).map(|flip| Ok((0, flip))),
                Ok(feeds::Fetched::Items { items, etag, last_modified }) => {
                    let (n, touched) = store::ingest_changed(c, &src, &items)?;
                    let flip = store::record_fetch_changed(c, &src.id, etag.as_deref(), last_modified.as_deref(), None)?;
                    Ok(Ok((n, touched || flip)))
                }
                Err(e) => {
                    let msg = e.to_string();
                    let flip = store::record_fetch_changed(c, &src.id, None, None, Some(&msg))?;
                    Ok(Err((AppError::External(format!("{}: {msg}", src.name)), flip)))
                }
            })
            .await;
        match outcome {
            Ok(Ok((n, flip))) => {
                added += n;
                status_changed |= flip;
            }
            Ok(Err((e, flip))) => {
                status_changed |= flip;
                failed.push(e.to_string());
            }
            Err(e) => failed.push(e.to_string()),
        }
    }
    if total > 0 && failed.len() == total {
        return Err(AppError::External(format!("every news source failed: {}", failed.join(" · "))));
    }
    Ok((added, added > 0 || status_changed))
}

pub async fn generate_news_briefing(db: &Db, day: &str) -> AppResult<briefing::Briefing> {
    if let Err(e) = crate::core::jobs::guarded("news", crate::core::jobs::Mode::Wait, refresh_news(db)).await {
        log::warn!("news refresh before briefing failed: {e}");
    }
    let since = fmt_utc(Utc::now() - Duration::hours(36));
    let ranked = db.call(move |c| store::stories(c, &since)).await?;
    let b = briefing::build(db, &ranked).await?;
    let json = serde_json::to_string(&b)?;
    let day = day.to_string();
    db.call(move |c| digests::save(c, Kind::News, &day, &json)).await?;
    Ok(b)
}
