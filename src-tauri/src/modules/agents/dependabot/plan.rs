//! Pure decisions for the Dependabot check: when it is due, which Dossier
//! repository a GitHub repository is, whether a repository's findings are new
//! enough to send again, and the one-line summary.

use chrono::{DateTime, Duration, Utc};

use super::model::RepoReport;
use crate::modules::agents::compose::plural;
use crate::modules::agents::gh::repo_slug;

/// A successful run is good for a week.
pub const EVERY_DAYS: i64 = 7;
/// After a failure that was not the network (gh missing, signed out), wait this long.
pub const FAILED_RETRY_HOURS: i64 = 6;
/// The same findings are not sent to a thread again within this many days.
pub const RESEND_DAYS: i64 = 6;

pub fn parse_instant(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Utc))
}

/// Due when no run has succeeded yet or the last success is a week old, and
/// no ordinary failure happened in the last few hours.
pub fn is_due(now: DateTime<Utc>, last_ok: Option<DateTime<Utc>>, last_failed: Option<DateTime<Utc>>) -> bool {
    let week_passed = last_ok.is_none_or(|t| now - t >= Duration::days(EVERY_DAYS));
    let cooling = last_failed.is_some_and(|t| now - t < Duration::hours(FAILED_RETRY_HOURS));
    week_passed && !cooling
}

/// When the next scheduled run is due; None means "the next time Dossier is online".
pub fn next_due(last_ok: Option<DateTime<Utc>>, last_failed: Option<DateTime<Utc>>) -> Option<DateTime<Utc>> {
    let week = last_ok.map(|t| t + Duration::days(EVERY_DAYS));
    let retry = last_failed.map(|t| t + Duration::hours(FAILED_RETRY_HOURS));
    match (week, retry) {
        (Some(w), Some(r)) => Some(w.max(r)),
        (w, r) => w.or(r),
    }
}

/// A registered agents repository: `(id, name, remote)`.
pub type DossierRepo = (i64, String, Option<String>);

/// The Dossier repository whose GitHub remote is `slug` (case-insensitive).
pub fn match_repo<'a>(slug: &str, repos: &'a [DossierRepo]) -> Option<&'a DossierRepo> {
    repos.iter().find(|(_, _, remote)| repo_slug(remote.as_deref()).is_some_and(|s| s.eq_ignore_ascii_case(slug)))
}

/// Identity of a repository's findings: its PR and alert numbers.
pub fn fingerprint(r: &RepoReport) -> String {
    let mut prs: Vec<i64> = r.prs.iter().map(|p| p.number).collect();
    let mut alerts: Vec<i64> = r.alerts.iter().map(|a| a.number).collect();
    prs.sort_unstable();
    alerts.sort_unstable();
    let pr = prs.iter().map(|n| format!("pr{n}"));
    let al = alerts.iter().map(|n| format!("alert{n}"));
    pr.chain(al).collect::<Vec<_>>().join(",")
}

/// Send unless the same findings already went to the thread in the last few days.
pub fn should_send(fp: &str, last_fp: Option<&str>, last_sent: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    if fp.is_empty() {
        return false;
    }
    let recent = last_sent.is_some_and(|t| now - t < Duration::days(RESEND_DAYS));
    !(recent && last_fp == Some(fp))
}

/// "4 PRs and 2 alerts across 3 repos"; "No open Dependabot PRs or alerts" when empty.
pub fn summary_line(reports: &[RepoReport]) -> String {
    let with: Vec<&RepoReport> = reports.iter().filter(|r| r.has_findings()).collect();
    let prs: usize = with.iter().map(|r| r.prs.len()).sum();
    let alerts: usize = with.iter().map(|r| r.alerts.len()).sum();
    let repos = plural(with.len(), "repo", "repos");
    match (prs, alerts) {
        (0, 0) => "No open Dependabot PRs or alerts".to_string(),
        (p, 0) => format!("{} across {repos}", plural(p, "PR", "PRs")),
        (0, a) => format!("{} across {repos}", plural(a, "alert", "alerts")),
        (p, a) => format!("{} and {} across {repos}", plural(p, "PR", "PRs"), plural(a, "alert", "alerts")),
    }
}

#[cfg(test)]
#[path = "plan_tests.rs"]
mod tests;
