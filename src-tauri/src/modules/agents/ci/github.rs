//! gh calls for CI, through `agents::gh` (argv only, a timeout, Homebrew
//! PATH, prompts off): workflow runs, PR checks and state, failed-step logs.
//! Repository slugs are validated by `gh::repo_slug` before they get here;
//! run ids are numbers. `--repo` names the repository, so gh runs from `/`.

use std::path::Path;

use super::parse::{self, failing_run_ids, parse_checks, parse_head_sha, parse_pr_state, Check, RunRow, RUN_FIELDS};
use crate::core::error::{AppError, AppResult};
use crate::core::net::is_network_error;
use crate::core::proc::exec;
use crate::modules::agents::gh::{self, argv, describe_gh_error, GH_TIMEOUT, LOG_TIMEOUT};

const RUN_LIMIT: &str = "20";

fn root() -> &'static Path {
    Path::new("/")
}

/// The repository's 20 newest workflow runs, on one branch when given.
pub async fn recent_runs(slug: &str, branch: Option<&str>) -> AppResult<Vec<RunRow>> {
    let mut args = argv(&["run", "list", "--repo", slug, "--limit", RUN_LIMIT, "--json", RUN_FIELDS]);
    if let Some(b) = branch {
        gh::check_branch(b)?;
        args.extend(argv(&["--branch", b]));
    }
    parse::parse_runs(&gh::gh(root(), &args, GH_TIMEOUT).await?)
}

/// `gh pr checks` exits 1 on failures and 8 while pending but still prints
/// JSON, so stdout decides; "no checks reported" means no CI.
pub async fn pr_checks(slug: &str, number: i64) -> AppResult<Vec<Check>> {
    let n = number.to_string();
    let args = argv(&["pr", "checks", &n, "--repo", slug, "--json", "name,state,link,bucket"]);
    let out = exec("gh", root(), &args, GH_TIMEOUT).await?;
    if let Some(v) = parse_checks(&out.stdout) {
        return Ok(v);
    }
    if (out.ok() && out.stdout.trim().is_empty()) || out.stderr.to_lowercase().contains("no checks reported") {
        return Ok(Vec::new());
    }
    Err(AppError::External(describe_gh_error("pr checks", &out.stderr)))
}

/// `open`, `merged` or `closed`.
pub async fn pr_state(slug: &str, number: i64) -> AppResult<String> {
    let n = number.to_string();
    let out = gh::gh(root(), &argv(&["pr", "view", &n, "--repo", slug, "--json", "state"]), GH_TIMEOUT).await?;
    parse_pr_state(&out).ok_or_else(|| AppError::External("gh pr view returned an unexpected answer".into()))
}

/// The pull request's current head commit SHA.
pub async fn pr_head_sha(slug: &str, number: i64) -> AppResult<String> {
    let n = number.to_string();
    let out = gh::gh(root(), &argv(&["pr", "view", &n, "--repo", slug, "--json", "headRefOid"]), GH_TIMEOUT).await?;
    parse_head_sha(&out).ok_or_else(|| AppError::External("gh pr view returned an unexpected head commit".into()))
}

/// `gh run view <id> --log-failed`. Err only when the network dropped (so a
/// check can be retried); any other failure becomes a note in place of the log.
pub async fn failed_log(slug: &str, run_id: i64) -> AppResult<String> {
    let id = run_id.to_string();
    let args = argv(&["run", "view", &id, "--repo", slug, "--log-failed"]);
    match exec("gh", root(), &args, LOG_TIMEOUT).await {
        Ok(o) if o.ok() && !o.stdout.trim().is_empty() => Ok(o.stdout),
        Ok(o) if o.ok() => Ok("(gh returned no failed-step log for this run.)".into()),
        Ok(o) => {
            let why = describe_gh_error("run view", &o.stderr);
            if is_network_error(&why) {
                return Err(AppError::External(why));
            }
            Ok(format!("(log unavailable: {why})"))
        }
        Err(e) if is_network_error(&e.to_string()) => Err(e),
        Err(e) => Ok(format!("(log unavailable: {e})")),
    }
}

/// The failed logs of up to `max` failing checks' runs; a log that cannot be
/// read is a note in its place.
pub async fn failing_logs(slug: &str, checks: &[Check], max: usize) -> Vec<(i64, String)> {
    let mut out = Vec::new();
    for id in failing_run_ids(checks, max) {
        let text = failed_log(slug, id).await.unwrap_or_else(|e| format!("(log unavailable: {e})"));
        out.push((id, text));
    }
    out
}
