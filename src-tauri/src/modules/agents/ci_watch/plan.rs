//! Pure decisions for the CI failures watch: which workflow runs count as new
//! failures, and the one-line summary.

use std::collections::HashSet;

use chrono::{DateTime, Duration, Utc};

use super::model::Group;
use crate::modules::agents::ci::RunRow;
use crate::modules::agents::compose::plural;

/// Failures older than this are never sent.
pub const WINDOW_HOURS: i64 = 48;
/// Groups listed in one message, and groups whose log is read.
pub const MAX_GROUPS: usize = 10;
pub const MAX_LOGS: usize = 3;

const FAILED: &[&str] = &["failure", "timed_out", "startup_failure"];
const DEPENDABOT_PREFIX: &str = "dependabot/";

pub fn parse_instant(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Utc))
}

pub fn is_failure(conclusion: &str) -> bool {
    FAILED.contains(&conclusion.to_ascii_lowercase().as_str())
}

fn is_success(conclusion: &str) -> bool {
    conclusion.eq_ignore_ascii_case("success")
}

/// The default branch or a Dependabot branch, unless an agent thread works on
/// it (the merge loop hands those failures back to their own thread). The
/// default branch always counts, even when a thread was started on it.
pub fn watched_branch(branch: &str, default_branch: &str, thread_branches: &HashSet<String>) -> bool {
    if branch.is_empty() {
        return false;
    }
    if branch == default_branch {
        return true;
    }
    branch.starts_with(DEPENDABOT_PREFIX) && branch.len() > DEPENDABOT_PREFIX.len() && !thread_branches.contains(branch)
}

/// Inputs for `new_failures` that describe the repository.
pub struct RepoRules<'a> {
    pub default_branch: &'a str,
    pub thread_branches: &'a HashSet<String>,
    pub handled: &'a HashSet<i64>,
}

/// Completed runs on watched branches, grouped by workflow and branch,
/// newest first inside each group.
fn grouped<'a>(runs: &'a [RunRow], rules: &RepoRules) -> Vec<(String, String, Vec<&'a RunRow>)> {
    let mut groups: Vec<(String, String, Vec<&RunRow>)> = Vec::new();
    let usable = runs.iter().filter(|r| {
        r.status.eq_ignore_ascii_case("completed") && watched_branch(&r.head_branch, rules.default_branch, rules.thread_branches)
    });
    for r in usable {
        let (wf, br) = (r.workflow(), r.head_branch.as_str());
        match groups.iter_mut().find(|(w, b, _)| w == wf && b == br) {
            Some(g) => g.2.push(r),
            None => groups.push((wf.to_string(), br.to_string(), vec![r])),
        }
    }
    for g in &mut groups {
        g.2.sort_by_key(|r| std::cmp::Reverse(parse_instant(&r.created_at)));
    }
    groups
}

/// Failed runs that are new: in the last 48 hours, not handled before, and
/// not followed by a successful run of the same workflow on the same branch.
/// Groups come newest first.
pub fn new_failures(runs: &[RunRow], rules: &RepoRules, now: DateTime<Utc>) -> Vec<Group> {
    let cutoff = now - Duration::hours(WINDOW_HOURS);
    let mut out: Vec<Group> = Vec::new();
    for (workflow, branch, list) in grouped(runs, rules) {
        let since_success = list.iter().take_while(|r| !is_success(&r.conclusion)).filter(|r| is_failure(&r.conclusion));
        let fresh: Vec<RunRow> = since_success
            .filter(|r| parse_instant(&r.created_at).is_some_and(|t| t >= cutoff))
            .filter(|r| !rules.handled.contains(&r.database_id))
            .map(|r| (*r).clone())
            .collect();
        if !fresh.is_empty() {
            out.push(Group { workflow, branch, runs: fresh });
        }
    }
    out.sort_by_key(|g| std::cmp::Reverse(parse_instant(&g.latest().created_at)));
    out
}

/// "2 failed runs in notes-ios" or "3 failed runs in 2 repos".
pub fn summary_line(runs: usize, repos: &[&str]) -> String {
    let runs = plural(runs, "failed run", "failed runs");
    match repos {
        [one] => format!("{runs} in {one}"),
        many => format!("{runs} in {}", plural(many.len(), "repo", "repos")),
    }
}

#[cfg(test)]
#[path = "plan_tests.rs"]
mod tests;
