//! Types for the CI failures watch. `CheckSummary` is stored as JSON on each
//! `agents_ci_checks` row; `CiWatchStatus` is what Settings → CI failures shows.

use serde::{Deserialize, Serialize};

use crate::modules::agents::ci::RunRow;

/// New failures of one workflow on one branch since its last success,
/// newest first. `runs[0]` is the one that is described and whose log is read.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub workflow: String,
    pub branch: String,
    pub runs: Vec<RunRow>,
}

impl Group {
    pub fn latest(&self) -> &RunRow {
        &self.runs[0]
    }

    #[cfg(test)]
    pub fn run_ids(&self) -> Vec<i64> {
        self.runs.iter().map(|r| r.database_id).collect()
    }
}

/// One group as the agent message shows it (times already in 12-hour local).
#[derive(Debug, Clone, PartialEq)]
pub struct GroupView {
    pub workflow: String,
    pub branch: String,
    pub event: String,
    pub sha: String,
    pub title: String,
    pub url: String,
    pub when: String,
    /// Failed runs in a row on this workflow and branch (1 when just this one).
    pub count: usize,
    /// Capped tail of `gh run view --log-failed`, when it was read.
    pub log: Option<String>,
}

/// What happened for one Dossier repository in a check.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct RepoResult {
    pub repo_id: i64,
    pub dossier_repo: String,
    /// `owner/name`.
    pub slug: String,
    /// New failed runs found (all runs of every group).
    pub new_runs: i64,
    /// Failures marked as seen without sending on the repository's first check.
    pub baselined: i64,
    /// True when the failures reached the CI thread in this check.
    pub sent: bool,
    pub thread_id: Option<String>,
    pub delivery: Option<String>,
    /// A non-network failure reading this repository.
    pub error: Option<String>,
}

/// What one check found. Only repositories with something to say are kept.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct CheckSummary {
    pub repos_checked: i64,
    pub repos: Vec<RepoResult>,
}

/// A stored check (`agents_ci_checks`).
#[derive(Debug, Clone, Serialize, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CheckView {
    pub id: i64,
    pub started_at: String,
    pub finished_at: String,
    /// `ok`, `failed` or `network`.
    pub status: String,
    /// `schedule` or `manual`.
    pub trigger: String,
    pub error: Option<String>,
    pub sent: i64,
    pub summary: CheckSummary,
}

/// A failure that was sent to a thread, for Settings.
#[derive(Debug, Clone, Serialize, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SentFailure {
    pub run_id: i64,
    pub dossier_repo: String,
    pub workflow: String,
    pub branch: String,
    pub title: String,
    pub url: String,
    pub thread_id: Option<String>,
    pub thread_title: Option<String>,
    pub sent_at: String,
}

/// What Settings → CI failures shows.
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CiWatchStatus {
    pub enabled: bool,
    pub last_check: Option<CheckView>,
    pub recent: Vec<SentFailure>,
    pub running: bool,
}

/// Payload of `agents://ci-watch`.
#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "agents://ci-watch")]
#[serde(rename_all = "camelCase")]
pub struct CiWatchFired {
    pub status: String,
    /// "CI · 2 failed runs in notes-ios"
    pub summary: String,
}
