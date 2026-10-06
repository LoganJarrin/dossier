//! Background work: calendars every 10 min, iCal subscriptions and mail every
//! 30 min, news every 2 h, and the 07:00 mail digest + AI briefing. Intervals carry jitter and a
//! job never overlaps itself. A sync tells the UI only when it changed rows or failed. Loops run through `core::net::run_every`: while offline they re-probe
//! about every 30 s and run as soon as the network is back, and a run that failed because the
//! network dropped is retried the same way.

use std::sync::Mutex;
use std::time::Duration;

use chrono::{Local, Timelike};
use tauri::{AppHandle, Manager, Runtime};

use super::news::store;
use crate::core::jobs;
use crate::core::net::{run_every, tick_of, Tick};
use super::digests::{self, Kind};
use super::accounts::store as accounts;
use super::ics;
use super::sync::{self, emit_updated};
use crate::core::db::Db;
use crate::core::error::AppResult;
use crate::core::AppState;

const CALENDAR_EVERY: Duration = Duration::from_secs(10 * 60);
const MAIL_EVERY: Duration = Duration::from_secs(30 * 60);
const ICS_EVERY: Duration = Duration::from_secs(30 * 60);
const NEWS_EVERY: Duration = Duration::from_secs(2 * 60 * 60);
const DAILY_CHECK_EVERY: Duration = Duration::from_secs(5 * 60);
pub const DAILY_HOUR: u32 = 7;

/// The 07:00 jobs' attempts today. A failure that isn't the network (a
/// missing key, an LLM error) retries a few times an hour apart, not every
/// five minutes and not only tomorrow.
static DAILY_ATTEMPTED: Mutex<Option<Attempt>> = Mutex::new(None);

/// Retries of a failed daily job, and the gap between them.
pub const DAILY_TRIES: u32 = 3;
pub const DAILY_RETRY_SECS: i64 = 60 * 60;

#[derive(Debug, Clone, PartialEq)]
pub struct Attempt {
    pub day: String,
    /// Tries made today; `DAILY_TRIES` or more means finished for the day.
    pub tries: u32,
    /// Unix seconds before which the next try waits.
    pub next_after: i64,
}

/// Whether the daily jobs should run now for `day` given the local hour.
pub fn daily_due(hour: u32, day: &str, now: i64, attempted: Option<&Attempt>) -> bool {
    hour >= DAILY_HOUR
        && match attempted.filter(|a| a.day == day) {
            None => true,
            Some(a) => a.tries < DAILY_TRIES && now >= a.next_after,
        }
}

/// The attempt record after a run: finished when nothing failed, else one
/// more try spent and the next one an hour away.
pub fn after_run(prev: Option<&Attempt>, day: &str, now: i64, failed: bool) -> Attempt {
    let tries = prev.filter(|a| a.day == day).map_or(0, |a| a.tries) + 1;
    Attempt { day: day.to_string(), tries: if failed { tries } else { DAILY_TRIES }, next_after: now + DAILY_RETRY_SECS }
}

pub fn setup<R: Runtime>(app: &AppHandle<R>) {
    let db = app.state::<AppState>().db.clone();
    spawn_sync(app, &db, "calendar", 20, CALENDAR_EVERY, |db| Box::pin(async move { sync::sync_calendars_changed(&db).await }));
    spawn_sync(app, &db, "mail", 45, MAIL_EVERY, |db| Box::pin(async move { sync::sync_mail_changed(&db).await }));
    spawn_sync(app, &db, "news", 60, NEWS_EVERY, |db| Box::pin(async move { sync::refresh_news_changed(&db).await.map(|(_, changed)| changed) }));
    spawn_sync(app, &db, "ics", 30, ICS_EVERY, |db| Box::pin(async move { ics::sync::sync_all_changed(&db).await }));
    spawn_daily(app, &db);
}

/// A sync run: whether it changed what the UI shows.
type SyncFut = std::pin::Pin<Box<dyn std::future::Future<Output = AppResult<bool>> + Send>>;

/// Whether a sync run should tell the UI: when it changed rows, or when it
/// failed (a failed run may have stored part of its work, and its error shows).
pub fn should_emit(res: &AppResult<bool>) -> bool {
    !matches!(res, Ok(false))
}

/// Run one sync job on its schedule, telling the UI after a run that changed something.
fn spawn_sync<R: Runtime>(app: &AppHandle<R>, db: &Db, kind: &'static str, first_secs: u64, every: Duration, run: fn(Db) -> SyncFut) {
    let (app, db) = (app.clone(), db.clone());
    let schedule = jobs::Every { first: Duration::from_secs(first_secs), every, needs_network: true };
    jobs::spawn(kind, schedule, move || {
        let (app, fut) = (app.clone(), run(db.clone()));
        async move {
            let res = fut.await;
            if should_emit(&res) {
                emit_updated(&app, kind);
            }
            res
        }
    });
}

fn spawn_daily<R: Runtime>(app: &AppHandle<R>, db: &Db) {
    let (app, db) = (app.clone(), db.clone());
    tauri::async_runtime::spawn(async move {
        run_every(Duration::from_secs(90), DAILY_CHECK_EVERY, || run_daily_if_due(&app, &db)).await;
    });
}

fn set_attempted(attempt: Option<Attempt>) {
    if let Ok(mut g) = DAILY_ATTEMPTED.lock() {
        *g = attempt;
    }
}

/// `run_every` only calls this while online. A job that failed because the
/// network dropped clears the attempt so it runs again once the network is back.
async fn run_daily_if_due<R: Runtime>(app: &AppHandle<R>, db: &Db) -> Tick {
    let now = Local::now();
    let epoch = now.timestamp();
    let day = now.format("%Y-%m-%d").to_string();
    let attempted = DAILY_ATTEMPTED.lock().ok().and_then(|g| g.clone());
    if !daily_due(now.hour(), &day, epoch, attempted.as_ref()) {
        return Tick::Done;
    }
    // Counted before running, so a crash mid-run still uses up a try.
    set_attempted(Some(after_run(attempted.as_ref(), &day, epoch, true)));
    let d = day.clone();
    let state = db
        .call(move |c| {
            let has_mail = accounts::list_accounts(c)?.iter().any(|a| a.mail_enabled);
            let has_news = store::list_sources(c)?.iter().any(|s| s.enabled);
            let mail_done = digests::get(c, Kind::Mail, &d)?.is_some();
            let news_done = digests::get(c, Kind::News, &d)?.is_some();
            Ok((has_mail && !mail_done, has_news && !news_done))
        })
        .await;
    let Ok((want_mail, want_news)) = state else { return Tick::Done };
    let mut tick = Tick::Done;
    let mut failed = false;
    if want_mail {
        let res = crate::core::jobs::guarded("mail_digest", crate::core::jobs::Mode::Skip, sync::generate_mail_digest(db, &day)).await;
        if tick_of(&res) == Tick::NetworkFailed {
            tick = Tick::NetworkFailed;
        }
        match res {
            Ok(_) => emit_updated(app, "mail"),
            Err(e) => {
                failed = true;
                log::warn!("daily mail digest failed: {e}");
            }
        }
    }
    if want_news {
        let res = crate::core::jobs::guarded("news_briefing", crate::core::jobs::Mode::Skip, sync::generate_news_briefing(db, &day)).await;
        if tick_of(&res) == Tick::NetworkFailed {
            tick = Tick::NetworkFailed;
        }
        match res {
            Ok(_) => emit_updated(app, "news"),
            Err(e) => {
                failed = true;
                log::warn!("daily AI briefing failed: {e}");
            }
        }
    }
    if tick == Tick::NetworkFailed {
        // The digest that succeeded is stored, so only the failed one reruns.
        set_attempted(None);
    } else {
        set_attempted(Some(after_run(attempted.as_ref(), &day, epoch, failed)));
    }
    tick
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_runs_that_changed_something_or_failed_tell_the_ui() {
        assert!(should_emit(&Ok(true)));
        assert!(!should_emit(&Ok(false)));
        assert!(should_emit(&Err(crate::core::error::AppError::External("Gmail is unreachable".into()))));
    }

    #[test]
    fn daily_runs_once_after_seven() {
        let done = Attempt { day: "2026-10-06".into(), tries: DAILY_TRIES, next_after: 0 };
        let yesterday = Attempt { day: "2026-10-05".into(), ..done.clone() };
        assert!(!daily_due(6, "2026-10-06", 0, None));
        assert!(daily_due(7, "2026-10-06", 0, None));
        assert!(daily_due(22, "2026-10-06", 0, Some(&yesterday)));
        assert!(!daily_due(8, "2026-10-06", 0, Some(&done)));
    }

    #[test]
    fn a_failed_daily_job_retries_an_hour_later_a_few_times() {
        let day = "2026-10-06";
        let first = after_run(None, day, 1_000, true);
        assert!(!daily_due(8, day, 1_000 + 60, Some(&first)), "not straight away");
        assert!(daily_due(8, day, 1_000 + DAILY_RETRY_SECS, Some(&first)));
        let mut a = first;
        for _ in 1..DAILY_TRIES {
            a = after_run(Some(&a), day, 0, true);
        }
        assert!(!daily_due(23, day, i64::MAX, Some(&a)), "gives up for the day after {DAILY_TRIES} tries");
        assert!(!daily_due(9, day, i64::MAX, Some(&after_run(None, day, 0, false))), "a success finishes the day");
    }

}
