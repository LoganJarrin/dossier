//! Run the CI failures watch: every 15 minutes (about every 30 s while
//! offline, through `core::net::run_every`) check each enabled, registered
//! repository with a GitHub remote, store the check, then tell the owner.
//! One check at a time.

use std::time::Duration;

use chrono::Local;
use tauri::AppHandle;
use tauri_specta::Event as _;

use super::model::{CheckSummary, CiWatchFired, CiWatchStatus, RepoResult};
use super::plan;
use super::repo_check::{self, Ctx};
use super::store::{self, NewCheck};
use crate::core::db::Db;
use crate::core::jobs;
use crate::core::error::{AppError, AppResult};
use crate::core::quiet::NotifyKind;
use crate::core::time::now_rfc3339;
use crate::modules::agents::gh::repo_slug;
use crate::core::notify::notify;
use crate::core::net::is_network_app_error;

const FIRST: Duration = Duration::from_secs(90);
const EVERY: Duration = Duration::from_secs(15 * 60);

const JOB: &str = "agents.ci_watch";

pub fn is_running() -> bool {
    jobs::is_running(JOB)
}

pub fn start(app: AppHandle, db: Db) {
    let schedule = jobs::Every { first: FIRST, every: EVERY, needs_network: true };
    jobs::spawn(JOB, schedule, move || {
        let (app, db) = (app.clone(), db.clone());
        async move { tick(&app, &db).await }
    });
}

async fn is_enabled(db: &Db) -> bool {
    db.call(|c| Ok(store::enabled(c))).await.unwrap_or(false)
}

async fn tick(app: &AppHandle, db: &Db) -> AppResult<()> {
    if !is_enabled(db).await {
        return Ok(());
    }
    run_locked(app, db, "schedule").await.map(|_| ())
}

/// "Check now" from Settings.
pub async fn check_now(app: &AppHandle, db: &Db) -> AppResult<CheckSummary> {
    if !is_enabled(db).await {
        return Err(AppError::invalid("CI failures is turned off. Turn it on first."));
    }
    jobs::guarded(JOB, jobs::Mode::Skip, run_locked(app, db, "manual")).await?.ok_or_else(|| AppError::Conflict("A CI failures check is already running.".into()))
}

fn emit(app: &AppHandle, status: &str, summary: String) {
    if let Err(e) = (CiWatchFired { status: status.to_string(), summary }).emit(app) {
        log::warn!("ci watch event failed: {e}");
    }
}

async fn record(db: &Db, started: String, status: &'static str, trigger: &'static str, error: Option<String>, summary: CheckSummary) -> AppResult<()> {
    db.call(move |c| {
        let sent: i64 = summary.repos.iter().filter(|r| r.sent).map(|r| r.new_runs).sum();
        let finished = now_rfc3339();
        let check = NewCheck { started_at: &started, finished_at: &finished, status, trigger, error: error.as_deref(), sent, summary: &summary };
        store::insert_check(c, &check)?;
        store::prune_seen(c).map(|_| ())
    })
    .await
}

async fn run_locked(app: &AppHandle, db: &Db, trigger: &'static str) -> AppResult<CheckSummary> {
    let started = now_rfc3339();
    emit(app, "running", "Checking CI…".into());
    let repos = db.call(|c| store::repos(c)).await?;
    let checked_at = Local::now().format("%a, %b %-d at %-I:%M %p").to_string();
    let ctx = Ctx { app, db, checked_at };
    let mut summary = CheckSummary::default();
    for repo in &repos {
        let Some(slug) = repo_slug(repo.remote.as_deref()) else { continue };
        summary.repos_checked += 1;
        match repo_check::check_repo(&ctx, repo, slug).await {
            Ok(Some(r)) => summary.repos.push(r),
            Ok(None) => {}
            Err(e) => {
                let status = if is_network_app_error(&e) { "network" } else { "failed" };
                record(db, started, status, trigger, Some(e.to_string()), summary).await?;
                emit(app, status, e.to_string());
                return Err(e);
            }
        }
    }
    record(db, started, "ok", trigger, None, summary.clone()).await?;
    announce(app, &summary);
    Ok(summary)
}

/// The event for Settings and, when failures reached a thread, a notification.
fn announce(app: &AppHandle, summary: &CheckSummary) {
    let sent: Vec<&RepoResult> = summary.repos.iter().filter(|r| r.sent).collect();
    if sent.is_empty() {
        emit(app, "ok", "CI · no new failures sent".into());
        return;
    }
    let runs: i64 = sent.iter().map(|r| r.new_runs).sum();
    let names: Vec<&str> = sent.iter().map(|r| r.dossier_repo.as_str()).collect();
    let line = format!("CI · {}", plan::summary_line(runs as usize, &names));
    emit(app, "ok", line.clone());
    let body = match sent.len() {
        1 => "Sent to the CI thread. The details are in Settings → CI failures.".to_string(),
        n => format!("Sent to {n} CI threads. The details are in Settings → CI failures."),
    };
    notify(app, NotifyKind::AgentUpdate, &line, &body);
}

/// What Settings shows.
pub async fn status(db: &Db) -> AppResult<CiWatchStatus> {
    let (enabled, last_check, recent) =
        db.call(|c| Ok((store::enabled(c), store::latest_check(c)?, store::recent_sent(c)?))).await?;
    Ok(CiWatchStatus { enabled, last_check, recent, running: is_running() })
}
