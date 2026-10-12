//! Put study blocks on Google Calendar (opt-in): create the "Dossier · Study"
//! calendar once per account, then upsert today + the next six days of timed
//! blocks, keyed by `dossierId` in private extended properties, and delete
//! events for blocks that disappeared. Only that calendar is ever written.
//!
//! Runs after study days change (debounced), on launch, and daily.

use std::sync::Mutex;
use std::time::Duration;

use chrono::{NaiveDate, Utc};

use super::gcal_map::{self, APP, CALENDAR_NAME};
use super::{gcal_store, school_source, settings};
use crate::core::day;
use crate::core::db::Db;
use crate::core::jobs;
use crate::core::error::{AppError, AppResult};
use crate::modules::integrations::google::calendar_write::{self as gcal, EventBody};
use crate::modules::integrations::accounts;
use crate::modules::integrations::google::scopes;
use crate::modules::integrations::calendars::store as integrations_calendars;
use crate::core::time::now_utc;

/// Today and the next six days.
pub const DAYS: i64 = 7;
const DEBOUNCE: Duration = Duration::from_secs(4);
const FIRST_RUN: Duration = Duration::from_secs(75);
const CHECK_EVERY: Duration = Duration::from_secs(15 * 60);
const FULL_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

const JOB: &str = "study.gcal";
static REQUESTS: jobs::Debounced = jobs::Debounced::new(DEBOUNCE);
/// Local day of the last successful run, to re-sync when the day rolls over.
static LAST_DAY: Mutex<Option<NaiveDate>> = Mutex::new(None);

/// What one sync did, for the Settings line.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    pub created: usize,
    pub updated: usize,
    pub deleted: usize,
}

pub fn reconnect_hint(account: &str) -> String {
    format!("Reconnect {account} under Settings → Connected accounts to allow writing study blocks.")
}

struct Prep {
    account: String,
    calendar: Option<String>,
    tz: String,
    today: NaiveDate,
    window: (String, String),
    desired: Vec<EventBody>,
}

fn prepare(c: &rusqlite::Connection, account: String) -> AppResult<Prep> {
    if !scopes::has_scope(c, &account, scopes::CALENDAR_APP_CREATED)? {
        return Err(AppError::invalid(reconnect_hint(&account)));
    }
    let tz = settings::effective_timezone(c);
    let today = Utc::now().with_timezone(&tz).date_naive();
    let window = (school_source::midnight_utc(today, tz), school_source::midnight_utc(day::shift(today, DAYS), tz));
    let desired = gcal_store::planned_blocks(c, today, DAYS)?
        .iter()
        .filter_map(|b| gcal_map::to_event(b, tz.name()))
        .collect();
    Ok(Prep { calendar: gcal_store::calendar_for(c, &account)?, account, tz: tz.name().to_string(), today, window, desired })
}

/// The calendar to write to: the stored one if Google still has it, else a
/// new one (created once, hidden in Dossier's own calendar view because
/// Today already shows the blocks).
async fn ensure_calendar(db: &Db, token: &str, p: &Prep) -> AppResult<String> {
    if let Some(id) = &p.calendar {
        if gcal::calendar_exists(token, &p.account, id).await? {
            return Ok(id.clone());
        }
        let a = p.account.clone();
        db.call(move |c| gcal_store::forget_calendar(c, &a)).await?;
    }
    let id = gcal::create_calendar(token, CALENDAR_NAME, &p.tz).await?;
    gcal::check_target(&p.account, &id)?;
    let (a, i) = (p.account.clone(), id.clone());
    db.call(move |c| {
        gcal_store::save_calendar(c, &a, &i)?;
        integrations_calendars::add_hidden_calendar(c, &a, &i, CALENDAR_NAME)
    })
    .await?;
    Ok(id)
}

async fn sync_account(db: &Db, account: String) -> AppResult<Outcome> {
    let p = db.call(move |c| prepare(c, account)).await?;
    let token = accounts::token(db, &p.account).await?;
    let cal = ensure_calendar(db, &token, &p).await?;
    let existing = gcal::list_app_events(&token, &p.account, &cal, APP, (&p.window.0, &p.window.1)).await?;
    let plan = gcal_map::diff(&p.desired, &existing);

    let mut placed: Vec<(String, EventBody)> = plan.keep.clone();
    let mut errors = Vec::new();
    let mut out = Outcome::default();
    for e in &plan.create {
        match gcal::insert_event(&token, &p.account, &cal, e).await {
            Ok(id) => {
                placed.push((id, e.clone()));
                out.created += 1;
            }
            Err(err) => errors.push(err.to_string()),
        }
    }
    for (id, e) in &plan.update {
        match gcal::update_event(&token, &p.account, &cal, id, e).await {
            Ok(()) => {
                placed.push((id.clone(), e.clone()));
                out.updated += 1;
            }
            Err(err) => errors.push(err.to_string()),
        }
    }
    for id in &plan.delete {
        match gcal::delete_event(&token, &p.account, &cal, id).await {
            Ok(()) => out.deleted += 1,
            Err(err) => errors.push(err.to_string()),
        }
    }
    let (a, today) = (p.account.clone(), p.today);
    db.call(move |c| gcal_store::record_mapping(c, &a, &cal, today, &placed, &now_utc())).await?;
    match errors.first() {
        None => Ok(out),
        Some(first) => Err(AppError::External(format!("{} of the study block changes failed: {first}", errors.len()))),
    }
}

/// Remove the upcoming study blocks Dossier wrote to `account`'s calendar,
/// after syncing moved to another account, so stale copies don't linger.
/// The calendar itself stays.
pub async fn clear_account(db: &Db, account: String) -> AppResult<usize> {
    jobs::guarded(JOB, jobs::Mode::Wait, clear_account_once(db, account)).await.map(Option::unwrap_or_default)
}

async fn clear_account_once(db: &Db, account: String) -> AppResult<usize> {
    let a = account.clone();
    let (cal, tz) = db.call(move |c| Ok((gcal_store::calendar_for(c, &a)?, settings::effective_timezone(c)))).await?;
    let Some(cal) = cal else { return Ok(0) };
    let today = Utc::now().with_timezone(&tz).date_naive();
    let window = (school_source::midnight_utc(today, tz), school_source::midnight_utc(day::shift(today, DAYS), tz));
    let token = accounts::token(db, &account).await?;
    let existing = gcal::list_app_events(&token, &account, &cal, APP, (&window.0, &window.1)).await?;
    let mut removed = 0;
    for e in &existing {
        if gcal::delete_event(&token, &account, &cal, &e.event_id).await.is_ok() {
            removed += 1;
        }
    }
    let a = account.clone();
    db.call(move |c| {
        c.execute("DELETE FROM study_gcal_events WHERE account = ?1", [&a])?;
        Ok(())
    })
    .await?;
    Ok(removed)
}

/// Today in Study's timezone, the same day the sync window uses.
async fn study_today(db: &Db) -> NaiveDate {
    db.call(|c| Ok(settings::effective_timezone(c)))
        .await
        .map(|tz| Utc::now().with_timezone(&tz).date_naive())
        .unwrap_or_else(|_| chrono::Local::now().date_naive())
}

/// One full sync, recording its outcome. Does nothing while the feature is off.
/// One sync; waits for a running one, so they never overlap.
pub async fn run(db: &Db) -> AppResult<Outcome> {
    jobs::guarded(JOB, jobs::Mode::Wait, run_once(db)).await.map(Option::unwrap_or_default)
}

async fn run_once(db: &Db) -> AppResult<Outcome> {
    let Some(account) = db.call(|c| Ok(settings::google_blocks_account(c))).await? else {
        return Ok(Outcome::default());
    };
    let res = sync_account(db, account).await;
    let err = res.as_ref().err().map(|e| e.to_string());
    db.call(move |c| gcal_store::record_outcome(c, &now_utc(), err.as_deref())).await?;
    if let Ok(o) = &res {
        log::info!("study: google calendar sync: {} created, {} updated, {} deleted", o.created, o.updated, o.deleted);
        let today = study_today(db).await;
        if let Ok(mut g) = LAST_DAY.lock() {
            *g = Some(today);
        }
    }
    res
}

/// Ask for a sync soon. Bursts of changes (ticking several blocks) collapse
/// into one run; a request during a run queues one more after it.
pub fn request(db: &Db) {
    let db = db.clone();
    REQUESTS.request(move || async move {
        if let Err(e) = run(&db).await {
            log::warn!("study: google calendar sync failed: {e}");
        }
    });
}

/// On launch, whenever the local day changes, and every six hours.
pub fn spawn(db: Db) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_RUN).await;
        let mut since_full = Duration::ZERO;
        let mut first = true;
        loop {
            let today = study_today(&db).await;
            let rolled = LAST_DAY.lock().map(|g| *g != Some(today)).unwrap_or(true);
            if first || rolled || since_full >= FULL_EVERY {
                if let Err(e) = run(&db).await {
                    log::warn!("study: google calendar sync failed: {e}");
                }
                since_full = Duration::ZERO;
                first = false;
            }
            tokio::time::sleep(CHECK_EVERY).await;
            since_full += CHECK_EVERY;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_scope_asks_for_a_reconnect() {
        let c = super::super::test_conn();
        c.execute("INSERT INTO integrations_google_accounts(email) VALUES ('old@gmail.com')", []).unwrap();
        let err = prepare(&c, "old@gmail.com".into()).err().unwrap().to_string();
        assert!(err.contains("Reconnect old@gmail.com"), "{err}");
    }

    #[test]
    fn prepare_builds_seven_days_of_events() {
        let c = super::super::test_conn();
        c.execute(
            "INSERT INTO integrations_google_accounts(email, granted_scopes) VALUES ('me@gmail.com', ?1)",
            [scopes::CALENDAR_APP_CREATED],
        )
        .unwrap();
        let p = prepare(&c, "me@gmail.com".into()).unwrap();
        assert!(p.calendar.is_none());
        assert!(p.window.0 < p.window.1);
        let days: std::collections::BTreeSet<_> = p.desired.iter().map(|e| e.start.date()).collect();
        assert_eq!(days.len() as i64, DAYS);
        assert!(p.desired.iter().all(|e| e.dossier_id.starts_with("study:")));
    }
}
