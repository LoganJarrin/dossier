//! One repository in a CI failures check: read its recent workflow runs,
//! pick the new failures, read their failed logs and send one message to
//! the repository's long-lived "CI" thread through `agents::inbox`. On the
//! repository's first check the failures already there are only marked seen.

use chrono::{Local, Utc};
use tauri::AppHandle;

use super::model::{Group, GroupView, RepoResult};
use super::plan::{self, RepoRules};
use super::store::{self, Seen, WatchedRepo};
use super::message;
use crate::modules::agents::ci::github;
use crate::core::db::Db;
use crate::core::error::AppResult;
use crate::core::time::now_rfc3339;
use crate::modules::agents::inbox::{self, Delivery, Kind, Message, Standing};
use crate::modules::agents::model::Thread;
use crate::modules::agents::routing::ModelChoice;
use crate::core::net::is_network_app_error;

const THREAD_TITLE: &str = "CI";
const MODEL: ModelChoice = ModelChoice::Auto;

/// Shared by every repository in one check.
pub struct Ctx<'a> {
    pub app: &'a AppHandle,
    pub db: &'a Db,
    /// "Tue, Oct 20 at 4:30 PM"
    pub checked_at: String,
}

/// "Tue, Oct 20 at 4:30 PM" in local time.
pub fn local_label(iso: &str) -> String {
    plan::parse_instant(iso)
        .map(|t| t.with_timezone(&Local).format("%a, %b %-d at %-I:%M %p").to_string())
        .unwrap_or_else(|| iso.to_string())
}

/// What there is to say about the repository, if anything. Err only when the
/// network dropped or the database failed, which ends the whole check.
pub async fn check_repo(ctx: &Ctx<'_>, repo: &WatchedRepo, slug: String) -> AppResult<Option<RepoResult>> {
    let base = RepoResult { repo_id: repo.id, dossier_repo: repo.name.clone(), slug: slug.clone(), ..Default::default() };
    let runs = match github::recent_runs(&slug, None).await {
        Ok(r) => r,
        Err(e) if is_network_app_error(&e) => return Err(e),
        Err(e) => return Ok(Some(RepoResult { error: Some(e.to_string()), ..base })),
    };
    let id = repo.id;
    let (branches, handled, baseline) =
        ctx.db.call(move |c| Ok((store::thread_branches(c, id)?, store::handled(c, id)?, store::has_baseline(c, id)?))).await?;
    let rules = RepoRules { default_branch: &repo.default_branch, thread_branches: &branches, handled: &handled };
    let mut groups = plan::new_failures(&runs, &rules, Utc::now());
    if !baseline {
        let n = mark_baseline(ctx.db, id, &groups).await?;
        return Ok((n > 0).then(|| RepoResult { baselined: n, ..base }));
    }
    if groups.is_empty() {
        return Ok(None);
    }
    groups.truncate(plan::MAX_GROUPS);
    let new_runs: usize = groups.iter().map(|g| g.runs.len()).sum();
    let views = views_with_logs(&slug, &groups).await?;
    let text = message::compose(&repo.name, &slug, &ctx.checked_at, &views);
    let result = RepoResult { new_runs: new_runs as i64, ..base };
    Ok(Some(send(ctx, id, &groups, text, result).await))
}

fn seen_rows<'a>(groups: &'a [Group], first: &'a str, rest: &'a str, thread: Option<&'a str>) -> Vec<Seen<'a>> {
    let mut rows = Vec::new();
    for g in groups {
        for (i, r) in g.runs.iter().enumerate() {
            rows.push(Seen {
                run_id: r.database_id,
                outcome: if i == 0 { first } else { rest },
                workflow: &g.workflow,
                branch: &g.branch,
                title: &r.display_title,
                url: &r.url,
                thread_id: thread,
            });
        }
    }
    rows
}

/// The repository's first check: remember what is failing now without sending.
async fn mark_baseline(db: &Db, repo_id: i64, groups: &[Group]) -> AppResult<i64> {
    let groups = groups.to_vec();
    let n: usize = groups.iter().map(|g| g.runs.len()).sum();
    db.call(move |c| {
        let at = now_rfc3339();
        let rows = seen_rows(&groups, "baseline", "baseline", None);
        store::mark_seen(c, repo_id, &rows, &at)?;
        store::set_baseline(c, repo_id, &at)
    })
    .await?;
    Ok(n as i64)
}

/// Each group as the message shows it; the first few with their failed log.
async fn views_with_logs(slug: &str, groups: &[Group]) -> AppResult<Vec<GroupView>> {
    let mut raw = Vec::new();
    for g in groups.iter().take(plan::MAX_LOGS) {
        let id = g.latest().database_id;
        raw.push((id, github::failed_log(slug, id).await?));
    }
    let logs = crate::modules::agents::compose::cap_logs(&raw);
    Ok(groups
        .iter()
        .map(|g| {
            let r = g.latest();
            GroupView {
                workflow: g.workflow.clone(),
                branch: g.branch.clone(),
                event: r.event.clone(),
                sha: r.head_sha.clone(),
                title: r.display_title.clone(),
                url: r.url.clone(),
                when: local_label(&r.created_at),
                count: g.runs.len(),
                log: logs.iter().find(|(id, _)| *id == r.database_id).map(|(_, l)| l.clone()),
            }
        })
        .collect())
}

/// Deliver the message; failures stay unmarked (and are retried next check)
/// unless it reached the thread.
async fn send(ctx: &Ctx<'_>, repo_id: i64, groups: &[Group], text: String, result: RepoResult) -> RepoResult {
    let to = Standing { kind: Kind::Ci, owner_id: 0, repo_id, title: THREAD_TITLE, model: MODEL };
    match inbox::deliver(ctx.app, ctx.db, &to, Message::new(text)).await {
        Ok(Delivery::Deferred(why)) => RepoResult { delivery: Some(format!("Waiting: {why}.")), ..result },
        Ok(outcome) => match outcome.thread().cloned() {
            Some(thread) => record_sent(ctx, repo_id, groups, thread, result).await,
            None => RepoResult { delivery: Some("Not sent: delivery returned no thread.".into()), ..result },
        },
        Err(e) => {
            log::warn!("ci watch: sending {} failed: {e}", result.slug);
            RepoResult { delivery: Some(format!("Not sent: {e}")), ..result }
        }
    }
}

async fn record_sent(ctx: &Ctx<'_>, repo_id: i64, groups: &[Group], thread: Thread, result: RepoResult) -> RepoResult {
    let (groups, tid) = (groups.to_vec(), thread.id.clone());
    let marked = ctx
        .db
        .call(move |c| {
            let rows = seen_rows(&groups, "sent", "covered", Some(tid.as_str()));
            store::mark_seen(c, repo_id, &rows, &now_rfc3339())
        })
        .await;
    if let Err(e) = marked {
        log::warn!("ci watch: could not record sent runs for {}: {e}", result.slug);
    }
    RepoResult { sent: true, thread_id: Some(thread.id.clone()), delivery: Some(format!("Sent to “{}”.", thread.title)), ..result }
}
