//! Run the Dependabot check: collect from GitHub, send each registered
//! repository's findings to its long-lived "Dependabot" thread through
//! `agents::inbox`, store the run, then tell the owner. One run at a time.

use std::path::Path;
use std::time::Duration;

use chrono::{Local, SecondsFormat, Utc};
use tauri::{AppHandle, Manager};
use tauri_specta::Event as _;

use super::model::{DependabotFired, DependabotStatus, RepoReport, RunSummary, ALERTS_DISABLED, ALERTS_FORBIDDEN, NOT_SENT_NOTE, WAITING_NOTE};
use super::plan::{self, DossierRepo};
use super::store::{self, NewRun};
use super::{collect, message};
use crate::core::db::Db;
use crate::core::jobs;
use crate::core::error::{AppError, AppResult};
use crate::core::quiet::NotifyKind;
use crate::core::time::now_rfc3339;
use crate::modules::agents::inbox::{self, Delivery, Kind, Message, Standing};
use crate::modules::agents::routing::ModelChoice;
use crate::core::notify::notify;
use crate::modules::agents::AgentsState;
use crate::core::net::is_network_app_error;

const THREAD_TITLE: &str = "Dependabot";
const MODEL: ModelChoice = ModelChoice::Auto;
/// First look after launch, then how often to ask whether a run is due.
const FIRST: Duration = Duration::from_secs(120);
const CHECK_EVERY: Duration = Duration::from_secs(60 * 60);

const JOB: &str = "agents.dependabot";

pub fn is_running() -> bool {
    jobs::is_running(JOB)
}

/// The weekly loop: hourly (every 30 s while offline) ask whether a run is due.
pub fn start(app: AppHandle, db: Db) {
    let schedule = jobs::Every { first: FIRST, every: CHECK_EVERY, needs_network: true };
    jobs::spawn(JOB, schedule, move || {
        let (app, db) = (app.clone(), db.clone());
        async move { tick(&app, &db).await }
    });
}

async fn tick(app: &AppHandle, db: &Db) -> AppResult<()> {
    let due = db.call(|c| store::schedule_marks(c)).await.map(|(ok, failed)| {
        plan::is_due(Utc::now(), ok.as_deref().and_then(plan::parse_instant), failed.as_deref().and_then(plan::parse_instant))
    });
    match due {
        Ok(true) => {}
        Ok(false) => return Ok(()),
        Err(e) => {
            log::warn!("dependabot: could not read the schedule: {e}");
            return Ok(());
        }
    }
    run_locked(app, db, "schedule").await.map(|_| ())
}

/// "Check now" from Settings.
pub async fn check_now(app: &AppHandle, db: &Db) -> AppResult<RunSummary> {
    jobs::guarded(JOB, jobs::Mode::Skip, run_locked(app, db, "manual")).await?.ok_or_else(|| AppError::Conflict("A Dependabot check is already running.".into()))
}

fn emit(app: &AppHandle, status: &str, summary: String) {
    if let Err(e) = (DependabotFired { status: status.to_string(), summary }).emit(app) {
        log::warn!("dependabot event failed: {e}");
    }
}

async fn record(db: &Db, started: String, status: &'static str, trigger: &'static str, error: Option<String>, summary: RunSummary) -> AppResult<()> {
    db.call(move |c| {
        let finished = now_rfc3339();
        let run = NewRun { started_at: &started, finished_at: &finished, status, trigger, error: error.as_deref(), summary: &summary };
        store::insert_run(c, &run).map(|_| ())
    })
    .await
}

async fn run_locked(app: &AppHandle, db: &Db, trigger: &'static str) -> AppResult<RunSummary> {
    let started = now_rfc3339();
    emit(app, "running", "Checking Dependabot…".into());
    let (reports, checked) = match collect::collect().await {
        Ok(v) => v,
        Err(e) => {
            let status = if is_network_app_error(&e) { "network" } else { "failed" };
            record(db, started, status, trigger, Some(e.to_string()), RunSummary::default()).await?;
            emit(app, status, e.to_string());
            return Err(e);
        }
    };
    let reports = deliver_all(app, db, reports).await;
    let waiting = reports.iter().filter(|r| r.undelivered()).count();
    let summary = summarise(reports, checked);
    // Findings that didn't reach a thread make this a failed run, so the
    // schedule retries in hours rather than a week from now.
    let (status, error) = match waiting {
        0 => ("ok", None),
        n => ("failed", Some(format!("{n} repositor{} still waiting to be sent; Dossier tries again in a few hours.", if n == 1 { "y is" } else { "ies are" }))),
    };
    record(db, started, status, trigger, error, summary.clone()).await?;
    announce(app, &summary);
    Ok(summary)
}

fn summarise(reports: Vec<RepoReport>, checked: usize) -> RunSummary {
    let alerts_off = reports
        .iter()
        .filter(|r| r.alerts_status == ALERTS_DISABLED || r.alerts_status == ALERTS_FORBIDDEN)
        .map(|r| r.repo.clone())
        .collect();
    let repos = reports.into_iter().filter(|r| r.has_findings() || r.error.is_some()).collect();
    RunSummary { repos_checked: checked as i64, repos, alerts_off }
}

/// The event for Settings and, when anything is open, a notification.
fn announce(app: &AppHandle, summary: &RunSummary) {
    let line = format!("Dependabot · {}", plan::summary_line(&summary.repos));
    emit(app, "ok", line.clone());
    if !summary.repos.iter().any(RepoReport::has_findings) {
        return;
    }
    let sent = summary.repos.iter().filter(|r| r.delivery.as_deref().is_some_and(|d| d.starts_with("Sent"))).count();
    let body = match sent {
        0 => "Nothing was sent to an agent. The details are in Settings → Dependabot.".to_string(),
        1 => "Sent to 1 agent thread. The details are in Settings → Dependabot.".to_string(),
        n => format!("Sent to {n} agent threads. The details are in Settings → Dependabot."),
    };
    notify(app, NotifyKind::AgentUpdate, &line, &body);
}

/// Shared by every delivery in one run.
struct Ctx<'a> {
    app: &'a AppHandle,
    db: &'a Db,
    checked_at: String,
}

/// Fill in each report's Dossier repository and send the findings of the
/// registered ones. Unregistered repositories are only reported.
async fn deliver_all(app: &AppHandle, db: &Db, reports: Vec<RepoReport>) -> Vec<RepoReport> {
    let repos = db.call(|c| store::dossier_repos(c)).await.unwrap_or_else(|e| {
        log::warn!("dependabot: could not read repositories: {e}");
        Vec::new()
    });
    let index: Vec<DossierRepo> = repos.iter().map(|(id, name, remote, _)| (*id, name.clone(), remote.clone())).collect();
    let running = app.try_state::<AgentsState>().is_some();
    let checked_at = Local::now().format("%a, %b %-d at %-I:%M %p").to_string();
    let mut out = Vec::with_capacity(reports.len());
    for report in reports {
        let Some((id, name, _)) = plan::match_repo(&report.repo, &index).cloned() else {
            out.push(report);
            continue;
        };
        let mut r = RepoReport { dossier_repo_id: Some(id), dossier_repo: Some(name.clone()), ..report };
        if r.has_findings() {
            let path = repos.iter().find(|x| x.0 == id).map(|x| x.3.clone()).unwrap_or_default();
            let pnpm = !path.is_empty() && Path::new(&path).join("pnpm-lock.yaml").exists();
            let (thread_id, note) = match running {
                false => (None, format!("{NOT_SENT_NOTE}agents are not running yet.")),
                true => {
                    let ctx = Ctx { app, db, checked_at: checked_at.clone() };
                    match send_one(&ctx, &r, id, &name, pnpm).await {
                        Ok(v) => v,
                        Err(e) => {
                            log::warn!("dependabot: sending {} failed: {e}", r.repo);
                            (None, format!("{NOT_SENT_NOTE}{e}"))
                        }
                    }
                }
            };
            r.thread_id = thread_id;
            r.delivery = Some(note);
        }
        out.push(r);
    }
    out
}

/// Send one repository's findings unless the same ones went out recently.
/// Returns the thread and a note for Settings.
async fn send_one(ctx: &Ctx<'_>, r: &RepoReport, repo_id: i64, name: &str, pnpm: bool) -> AppResult<(Option<String>, String)> {
    let now = Utc::now();
    let fp = plan::fingerprint(r);
    let existing = ctx.db.call(move |c| inbox::standing(c, Kind::Dependabot, 0, repo_id)).await?;
    if let Some(s) = &existing {
        if !plan::should_send(&fp, s.last_fingerprint.as_deref(), s.last_sent_at.as_deref().and_then(plan::parse_instant), now) {
            return Ok((Some(s.thread_id.clone()), "Already sent this week; nothing new since.".into()));
        }
    }
    let text = message::compose(r, name, &ctx.checked_at, pnpm);
    let to = Standing { kind: Kind::Dependabot, owner_id: 0, repo_id, title: THREAD_TITLE, model: MODEL };
    let delivery = inbox::deliver(ctx.app, ctx.db, &to, Message { text, fingerprint: Some(fp) }).await?;
    if let Delivery::Deferred(why) = &delivery {
        return Ok((existing.map(|s| s.thread_id), format!("{WAITING_NOTE}{why}.")));
    }
    let thread = delivery.thread().ok_or_else(|| AppError::Internal("delivery returned no thread".into()))?;
    Ok((Some(thread.id.clone()), format!("Sent to “{}”.", thread.title)))
}

/// What Settings shows.
pub async fn status(db: &Db) -> AppResult<DependabotStatus> {
    let (last_ok, latest, (ok_at, failed_at)) = db
        .call(|c| Ok((store::latest_run(c, Some("ok"))?, store::latest_run(c, None)?, store::schedule_marks(c)?)))
        .await?;
    let last_attempt = latest.filter(|a| last_ok.as_ref().is_none_or(|o| a.id != o.id));
    let next_due_at = plan::next_due(ok_at.as_deref().and_then(plan::parse_instant), failed_at.as_deref().and_then(plan::parse_instant))
        .map(|t| t.to_rfc3339_opts(SecondsFormat::Millis, true));
    Ok(DependabotStatus { last_ok, last_attempt, next_due_at, running: is_running() })
}
