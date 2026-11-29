//! The scheduled-prompt job. It sleeps until the earliest due time (or a
//! deferred run's retry), runs what is due through `agents::inbox`, then
//! works out the next wake-up; any change from Settings wakes it early to
//! recompute. Runs queue like any other, so the usage guard and the
//! concurrency cap apply.
//!
//! The sleep is cut into slices of at most 15 minutes, each checking the wall
//! clock, because the timer's clock stops while the Mac sleeps: a long sleep
//! would otherwise run late by however long the Mac was asleep.

use std::sync::LazyLock;
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, Utc};
use chrono_tz::Tz;
use tauri::AppHandle;
use tokio::sync::Notify;

use super::model::{ScheduleView, Target, OUTCOME_FAILED, OUTCOME_SENT, OUTCOME_SKIPPED, OUTCOME_STARTED, OUTCOME_WAITING};
use super::spec::{self, Plan};
use super::store::{self, Outcome, Stored};
use crate::core::db::Db;
use crate::core::error::AppResult;
use crate::core::jobs;
use crate::core::time::fmt_utc;
use crate::modules::agents::inbox::{self, Delivery, Kind, Message, NewThreadOpts, Standing};

const JOB: &str = "agents.schedules";
const MAX_SLICE: StdDuration = StdDuration::from_secs(15 * 60);
/// How often a deferred run is offered again.
const RETRY_EVERY: Duration = Duration::minutes(15);
/// After a failed pass (the database was busy), try again this soon.
const ERROR_BACKOFF: Duration = Duration::minutes(5);
/// The shortest sleep between passes.
const MIN_WAIT: Duration = Duration::minutes(1);

static WAKE: LazyLock<Notify> = LazyLock::new(Notify::new);

/// Recompute the next wake-up now (a schedule changed).
pub fn poke() {
    WAKE.notify_one();
}

/// The owner's time zone: the system zone, else UTC. Settings shows times
/// with the webview's zone, which is the same system zone.
pub fn local_tz() -> Tz {
    iana_time_zone::get_timezone().ok().and_then(|z| z.parse::<Tz>().ok()).unwrap_or(chrono_tz::UTC)
}

fn parse(s: Option<&str>) -> Option<DateTime<Utc>> {
    s.and_then(|s| DateTime::parse_from_rfc3339(s).ok()).map(|t| t.with_timezone(&Utc))
}

/// Start the loop. Called once agents run, so a run missed while Dossier was
/// closed is handled on the first pass.
pub fn start(app: AppHandle, db: Db) {
    tauri::async_runtime::spawn(async move {
        loop {
            let wake = match jobs::guarded(JOB, jobs::Mode::Wait, pass(&app, &db)).await {
                Ok(next) => next.flatten(),
                Err(e) => {
                    log::warn!("schedules: {e}");
                    Some(Utc::now() + ERROR_BACKOFF)
                }
            };
            wait_until(wake).await;
        }
    });
}

async fn wait_until(wake: Option<DateTime<Utc>>) {
    loop {
        let now = Utc::now();
        let slice = match wake {
            Some(t) if t <= now => return,
            Some(t) => (t - now).to_std().unwrap_or_default().min(MAX_SLICE),
            None => MAX_SLICE,
        };
        tokio::select! {
            _ = WAKE.notified() => return,
            _ = tokio::time::sleep(slice) => {}
        }
    }
}

/// The earliest due time or retry among enabled schedules.
pub fn next_wake(rows: &[Stored]) -> Option<DateTime<Utc>> {
    rows.iter()
        .filter(|s| s.view.enabled)
        .flat_map(|s| [parse(s.view.next_run_at.as_deref()), parse(s.retry_at.as_deref())])
        .flatten()
        .min()
}

async fn pass(app: &AppHandle, db: &Db) -> AppResult<Option<DateTime<Utc>>> {
    let tz = local_tz();
    let rows = db.call(|c| store::rows(c)).await?;
    for s in rows.iter().filter(|s| s.view.enabled) {
        if let Err(e) = step(app, db, s, tz, Utc::now()).await {
            log::warn!("schedules: “{}”: {e}", s.view.name);
        }
    }
    let rows = db.call(|c| store::rows(c)).await?;
    // A due time still in the past means a step failed; don't spin on it.
    let floor = Utc::now() + MIN_WAIT;
    Ok(next_wake(&rows).map(|t| t.max(floor)))
}

async fn step(app: &AppHandle, db: &Db, s: &Stored, tz: Tz, now: DateTime<Utc>) -> AppResult<()> {
    let v = &s.view;
    let id = v.id;
    let owed = parse(v.pending_due_at.as_deref()).zip(parse(s.retry_at.as_deref()));
    match spec::decide(v.spec, tz, parse(v.next_run_at.as_deref()), owed, now) {
        Plan::Wait { next: None } => Ok(()),
        Plan::Wait { next: Some(next) } => {
            let next = fmt_utc(next);
            db.call(move |c| store::set_next(c, id, &next)).await
        }
        Plan::Fire { due, next } => {
            let next = fmt_utc(next);
            db.call(move |c| {
                store::set_next(c, id, &next)?;
                store::set_pending(c, id, None, None)
            })
            .await?;
            fire(app, db, v, due, true).await
        }
        Plan::Retry { due } => fire(app, db, v, due, true).await,
        Plan::Skip { due, next } => {
            let next = fmt_utc(next);
            let note = format!(
                "Skipped the run due {}: Dossier was closed or the Mac was asleep for 12 hours or more.",
                spec::local_label(due, tz)
            );
            db.call(move |c| {
                store::set_next(c, id, &next)?;
                store::set_pending(c, id, None, None)?;
                store::record(c, id, &Outcome { outcome: OUTCOME_SKIPPED, note: Some(&note), thread_id: None, ran: false })
            })
            .await
        }
        Plan::GiveUp { due } => {
            let note = format!("Gave up on the run due {}: it could not be sent for 12 hours.", spec::local_label(due, tz));
            db.call(move |c| {
                store::set_pending(c, id, None, None)?;
                store::record(c, id, &Outcome { outcome: OUTCOME_SKIPPED, note: Some(&note), thread_id: None, ran: false })
            })
            .await
        }
    }
}

/// Send one run's prompt. A deferred delivery is kept as owed since `due`
/// and offered again every 15 minutes when `keep_owed` (the schedule is on);
/// otherwise it is only noted. Failures are recorded, not raised.
async fn fire(app: &AppHandle, db: &Db, v: &ScheduleView, due: DateTime<Utc>, keep_owed: bool) -> AppResult<()> {
    let id = v.id;
    let to = Standing { kind: Kind::Schedule, owner_id: id, repo_id: v.repo_id, title: &v.name, model: v.model };
    let opts = NewThreadOpts { permission_mode: Some(v.permission_mode.clone()), effort: v.effort.clone() };
    let res = match v.target {
        Target::NewThread => inbox::start_fresh(app, db, &to, v.prompt.clone(), &opts).await,
        Target::Continue => inbox::deliver_with(app, db, &to, Message::new(v.prompt.clone()), &opts).await,
    };
    match res {
        Ok(Delivery::Deferred(why)) if !keep_owed => {
            let note = format!("Not sent: {why}.");
            db.call(move |c| store::record(c, id, &Outcome { outcome: OUTCOME_SKIPPED, note: Some(&note), thread_id: None, ran: false })).await
        }
        Ok(Delivery::Deferred(why)) => {
            let (owed, retry) = (fmt_utc(due), fmt_utc(Utc::now() + RETRY_EVERY));
            let note = format!("Waiting: {why}. Dossier offers it again every 15 minutes for up to 12 hours.");
            db.call(move |c| {
                store::set_pending(c, id, Some(&owed), Some(&retry))?;
                store::record(c, id, &Outcome { outcome: OUTCOME_WAITING, note: Some(&note), thread_id: None, ran: false })
            })
            .await
        }
        Ok(d) => {
            let started = matches!(d, Delivery::Started(_));
            let outcome = if started { OUTCOME_STARTED } else { OUTCOME_SENT };
            let (tid, note) = match d.thread() {
                Some(t) if started => (Some(t.id.clone()), format!("Started “{}”.", t.title)),
                Some(t) => (Some(t.id.clone()), format!("Sent to “{}”.", t.title)),
                None => (None, String::new()),
            };
            db.call(move |c| {
                store::set_pending(c, id, None, None)?;
                store::record(c, id, &Outcome { outcome, note: Some(&note), thread_id: tid.as_deref(), ran: true })
            })
            .await
        }
        Err(e) => {
            log::warn!("schedules: “{}” could not run: {e}", v.name);
            let note = e.to_string();
            db.call(move |c| {
                store::set_pending(c, id, None, None)?;
                store::record(c, id, &Outcome { outcome: OUTCOME_FAILED, note: Some(&note), thread_id: None, ran: true })
            })
            .await
        }
    }
}

/// "Run now" from Settings: one run whatever the schedule (disabled ones
/// too); the next due time stays as it was.
pub async fn run_now(app: &AppHandle, db: &Db, id: i64) -> AppResult<ScheduleView> {
    let view = jobs::guarded(JOB, jobs::Mode::Wait, async {
        let s = db.call(move |c| store::get(c, id)).await?;
        fire(app, db, &s.view, Utc::now(), s.view.enabled).await?;
        Ok(db.call(move |c| store::get(c, id)).await?.view)
    })
    .await?;
    poke();
    view.ok_or_else(|| crate::core::error::AppError::Internal("the run did not happen".into()))
}
