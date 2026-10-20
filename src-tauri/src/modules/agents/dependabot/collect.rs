//! Ask GitHub, through the signed-in `gh` CLI, for every active repository
//! of the owner and their organisations, and for each one its open Dependabot
//! pull requests and security alerts. Calls go through `agents::gh` (argv
//! only, a timeout, Homebrew PATH, prompts off). A network failure anywhere
//! fails the whole collection so the run is retried when the network is back;
//! any other per-repository failure is recorded on that repository.

use std::path::Path;

use tokio::task::JoinSet;

use super::model::{RepoReport, ALERTS_ERROR, ALERTS_OK};
use super::parse;
use crate::core::error::{AppError, AppResult};
use crate::modules::agents::gh::{self, argv, describe_gh_error, GH_TIMEOUT};
use crate::core::net::is_network_error;

/// Repositories read at the same time.
const PARALLEL: usize = 4;
const REPO_LIMIT: &str = "200";

fn root() -> &'static Path {
    Path::new("/")
}

/// The signed-in user and every organisation they belong to.
async fn owners() -> AppResult<Vec<String>> {
    let login = gh::gh(root(), &argv(&["api", "user", "-q", ".login"]), GH_TIMEOUT).await?;
    let login = login.trim().to_string();
    if !parse::valid_owner(&login) {
        return Err(AppError::External("gh did not return a GitHub login. Run `gh auth status` in a terminal.".into()));
    }
    let mut out = vec![login];
    match gh::gh(root(), &argv(&["org", "list", "--limit", "100"]), GH_TIMEOUT).await {
        Ok(text) => {
            for org in parse::parse_orgs(&text) {
                if !out.contains(&org) {
                    out.push(org);
                }
            }
        }
        Err(e) if is_network_error(&e.to_string()) => return Err(e),
        Err(e) => log::warn!("dependabot: could not list organisations, checking only the user's repositories: {e}"),
    }
    Ok(out)
}

async fn repos_of(owner: &str) -> AppResult<Vec<String>> {
    let args = argv(&[
        "repo", "list", owner, "--limit", REPO_LIMIT, "--no-archived", "--source", "--json", "nameWithOwner,isArchived,isFork",
    ]);
    parse::parse_repo_list(&gh::gh(root(), &args, GH_TIMEOUT).await?)
}

async fn prs_of(slug: &str) -> AppResult<Vec<super::model::DepPr>> {
    let args = argv(&[
        "pr", "list", "-R", slug, "--author", "app/dependabot", "--state", "open", "--limit", "100", "--json",
        "number,title,url,createdAt,mergeable,statusCheckRollup,headRefName",
    ]);
    parse::parse_prs(&gh::gh(root(), &args, GH_TIMEOUT).await?)
}

/// Open alerts, or the reason they cannot be read (`disabled` / `forbidden`).
async fn alerts_of(slug: &str) -> AppResult<(Vec<super::model::DepAlert>, &'static str)> {
    let path = format!("repos/{slug}/dependabot/alerts?state=open&per_page=100");
    let out = crate::core::proc::exec("gh", root(), &argv(&["api", &path]), GH_TIMEOUT).await?;
    if out.ok() {
        return Ok((parse::parse_alerts(&out.stdout)?, ALERTS_OK));
    }
    if let Some(why) = parse::alerts_unavailable(&out.stderr) {
        return Ok((Vec::new(), why));
    }
    Err(AppError::External(describe_gh_error("api dependabot/alerts", &out.stderr)))
}

/// Read one repository. Err only for network failures; anything else is
/// recorded on the report.
async fn read_repo(slug: String) -> AppResult<RepoReport> {
    let (prs_url, alerts_url) = parse::links(&slug);
    let mut report = RepoReport { repo: slug.clone(), prs_url, alerts_url, alerts_status: ALERTS_OK.into(), ..Default::default() };
    let mut errors = Vec::new();
    match prs_of(&slug).await {
        Ok(prs) => report.prs = prs,
        Err(e) if is_network_error(&e.to_string()) => return Err(e),
        Err(e) => errors.push(format!("pull requests: {e}")),
    }
    match alerts_of(&slug).await {
        Ok((alerts, status)) => {
            report.alerts = alerts;
            report.alerts_status = status.into();
        }
        Err(e) if is_network_error(&e.to_string()) => return Err(e),
        Err(e) => {
            report.alerts_status = ALERTS_ERROR.into();
            errors.push(format!("alerts: {e}"));
        }
    }
    if !errors.is_empty() {
        report.error = Some(errors.join(" · "));
    }
    Ok(report)
}

/// Every repository to check, deduplicated, in a stable order.
pub async fn all_repos() -> AppResult<Vec<String>> {
    let mut slugs = Vec::new();
    for owner in owners().await? {
        match repos_of(&owner).await {
            Ok(list) => slugs.extend(list),
            Err(e) if is_network_error(&e.to_string()) => return Err(e),
            // An organisation that refuses listing should not sink the whole run.
            Err(e) => log::warn!("dependabot: could not list repositories of {owner}: {e}"),
        }
    }
    slugs.sort_by_key(|s| s.to_lowercase());
    slugs.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    Ok(slugs)
}

/// Reports for every repository, at most `PARALLEL` at a time.
pub async fn collect() -> AppResult<(Vec<RepoReport>, usize)> {
    let slugs = all_repos().await?;
    let checked = slugs.len();
    let mut reports = Vec::with_capacity(checked);
    for chunk in slugs.chunks(PARALLEL) {
        let mut set = JoinSet::new();
        for slug in chunk {
            set.spawn(read_repo(slug.clone()));
        }
        while let Some(joined) = set.join_next().await {
            reports.push(joined??);
        }
    }
    reports.sort_by_key(|r| r.repo.to_lowercase());
    Ok((reports, checked))
}
