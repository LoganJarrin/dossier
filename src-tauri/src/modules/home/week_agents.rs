//! Agents for the Weekly Review: threads finished and failed per repo, runs
//! and cost, pull requests seen open, agent time and tokens per repo against
//! the week before, and what still needs attention now, all through
//! `agents::queries` and `agents::usage_report_store`.

use rusqlite::Connection;
use serde::Serialize;

use super::brief::{Section, SectionStatus, ThreadRef};
use super::brief_sources;
use crate::core::day::WeekRange;
use crate::core::error::AppResult;
use crate::modules::agents::queries;
use crate::modules::agents::usage_report::{self, Bounds, RepoUsage, Totals};
use crate::modules::agents::usage_report_store;

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RepoWeek {
    pub repo: String,
    /// Threads with a run that finished cleanly this week.
    pub finished: i64,
    /// Threads with a run that failed this week.
    pub failed: i64,
    pub runs: i64,
    /// `None` when no run this week recorded a cost.
    pub cost_usd: Option<f64>,
    /// Pull requests from `claude/*` branches seen open this week.
    pub prs_open: i64,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentsWeek {
    pub repos: Vec<RepoWeek>,
    pub finished: i64,
    pub failed: i64,
    /// Thread pull requests merged this week.
    pub merged: Option<i64>,
    pub runs: i64,
    pub cost_usd: Option<f64>,
    pub prs_open: i64,
    /// Current state, not this week's: threads waiting on the reader.
    pub needs_you: Vec<ThreadRef>,
    pub needs_you_count: i64,
    /// Finished runs not yet reviewed.
    pub review_count: i64,
    /// Agent time and tokens per repo this week, with last week's beside them.
    pub usage: Vec<RepoUsage>,
    pub usage_totals: Totals,
    pub prev_usage_totals: Totals,
}

/// Attach PR counts to repo rows; a repo with PRs but no runs gets its own row.
pub fn merge_prs(repos: &[RepoWeek], prs: &[(String, i64)]) -> Vec<RepoWeek> {
    let pr_count = |name: &str| prs.iter().filter(|(n, _)| n == name).map(|(_, k)| *k).sum::<i64>();
    let mut out: Vec<RepoWeek> = repos.iter().map(|r| RepoWeek { prs_open: pr_count(&r.repo), ..r.clone() }).collect();
    for (name, n) in prs {
        if !out.iter().any(|r| &r.repo == name) {
            out.push(RepoWeek { repo: name.clone(), finished: 0, failed: 0, runs: 0, cost_usd: None, prs_open: *n });
        }
    }
    out
}

/// Sum of the costs that were recorded; `None` when none were.
pub fn total_cost(repos: &[RepoWeek]) -> Option<f64> {
    let known: Vec<f64> = repos.iter().filter_map(|r| r.cost_usd).collect();
    (!known.is_empty()).then(|| known.iter().sum())
}

pub fn agents(c: &Connection, range: &WeekRange) -> AppResult<Section<AgentsWeek>> {
    // The brief's agents section already answers "is it set up" and "what needs you".
    let now = brief_sources::agents(c)?;
    let attention = match (now.status, now.data) {
        (SectionStatus::Ready, Some(a)) => a,
        _ => return Ok(Section::setup("Add a repository in Settings to run agents.")),
    };
    let (from, to) = range.utc_bounds();
    let (runs, merged) = queries::week_activity(c, &from, &to)?;
    let runs: Vec<RepoWeek> = runs
        .into_iter()
        .map(|r| RepoWeek { repo: r.repo, finished: r.finished, failed: r.failed, runs: r.runs, cost_usd: r.cost_usd, prs_open: 0 })
        .collect();
    let repos = merge_prs(&runs, &queries::open_prs_by_repo(c, &from, &to)?);
    let current = usage_report_store::by_repo(c, &Bounds::between(from.clone(), to.clone()))?;
    let (prev_from, prev_to) = range.prev().utc_bounds();
    let previous = usage_report_store::by_repo(c, &Bounds::between(prev_from, prev_to))?;
    let usage = usage_report::with_previous(current, &previous);
    Ok(Section::ready(AgentsWeek {
        usage_totals: usage_report::total(&usage),
        prev_usage_totals: usage_report::total(&previous),
        usage,
        finished: repos.iter().map(|r| r.finished).sum(),
        failed: repos.iter().map(|r| r.failed).sum(),
        merged: Some(merged),
        runs: repos.iter().map(|r| r.runs).sum(),
        cost_usd: total_cost(&repos),
        prs_open: repos.iter().map(|r| r.prs_open).sum(),
        repos,
        needs_you: attention.needs_you,
        needs_you_count: attention.needs_you_count,
        review_count: attention.review_count,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(repo: &str, runs: i64, cost: Option<f64>) -> RepoWeek {
        RepoWeek { repo: repo.into(), finished: 1, failed: 0, runs, cost_usd: cost, prs_open: 0 }
    }

    #[test]
    fn prs_join_repos_and_add_missing_ones() {
        let merged = merge_prs(&[row("dossier", 3, None)], &[("dossier".into(), 2), ("habits".into(), 1)]);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].prs_open, 2);
        assert_eq!((merged[1].repo.as_str(), merged[1].runs, merged[1].prs_open), ("habits", 0, 1));
    }

    #[test]
    fn cost_is_none_only_when_nothing_was_recorded() {
        assert_eq!(total_cost(&[row("a", 1, None)]), None);
        assert_eq!(total_cost(&[row("a", 1, Some(0.5)), row("b", 1, None), row("c", 1, Some(0.25))]), Some(0.75));
    }
}
