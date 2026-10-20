//! Types for the weekly Dependabot check. `RunSummary` is what is stored as
//! JSON on each `agents_dependabot_runs` row and what Settings shows.

use serde::{Deserialize, Serialize};

/// One open Dependabot pull request.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DepPr {
    pub number: i64,
    pub title: String,
    pub url: String,
    pub created_at: String,
    /// `mergeable`, `conflicting` or `unknown`.
    pub mergeable: String,
    /// `passing`, `failing`, `pending` or `none`.
    pub checks: String,
    pub branch: String,
}

/// One open Dependabot security alert.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DepAlert {
    pub number: i64,
    pub severity: String,
    pub package: String,
    pub ecosystem: String,
    pub manifest: String,
    pub summary: String,
    pub ghsa: Option<String>,
    pub patched: Option<String>,
    pub url: String,
}

/// Whether the alerts could be read for a repository.
pub const ALERTS_OK: &str = "ok";
/// Dependabot alerts are turned off for the repository (GitHub answered 403/404 saying so).
pub const ALERTS_DISABLED: &str = "disabled";
/// The gh token may not read alerts for this repository.
pub const ALERTS_FORBIDDEN: &str = "forbidden";
/// Some other failure; the reason is in `RepoReport::error`.
pub const ALERTS_ERROR: &str = "error";

/// Everything found for one GitHub repository.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RepoReport {
    /// `owner/name`.
    pub repo: String,
    pub prs: Vec<DepPr>,
    pub alerts: Vec<DepAlert>,
    pub alerts_status: String,
    /// A non-network failure reading this repository.
    pub error: Option<String>,
    /// Links for Settings.
    pub prs_url: String,
    pub alerts_url: String,
    /// The Dossier repository with this GitHub remote, if registered.
    pub dossier_repo_id: Option<i64>,
    pub dossier_repo: Option<String>,
    /// The thread the findings went to, and what happened.
    pub thread_id: Option<String>,
    pub delivery: Option<String>,
}

/// Delivery notes that mean the findings did not reach a thread yet.
pub const WAITING_NOTE: &str = "Waiting: ";
pub const NOT_SENT_NOTE: &str = "Not sent: ";

impl RepoReport {
    pub fn has_findings(&self) -> bool {
        !self.prs.is_empty() || !self.alerts.is_empty()
    }

    /// Findings that should have gone to a thread but did not.
    pub fn undelivered(&self) -> bool {
        self.has_findings() && self.delivery.as_deref().is_some_and(|d| d.starts_with(WAITING_NOTE) || d.starts_with(NOT_SENT_NOTE))
    }
}

/// What one run found. Only repositories with findings or errors are kept in
/// `repos`; repositories whose alerts are off are listed by name.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RunSummary {
    pub repos_checked: i64,
    pub repos: Vec<RepoReport>,
    pub alerts_off: Vec<String>,
}

/// A stored run (`agents_dependabot_runs`).
#[derive(Debug, Clone, Serialize, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RunView {
    pub id: i64,
    pub started_at: String,
    pub finished_at: String,
    /// `ok`, `failed` or `network` (the network dropped; retried when it is back).
    pub status: String,
    /// `schedule` or `manual`.
    pub trigger: String,
    pub error: Option<String>,
    pub prs: i64,
    pub alerts: i64,
    pub summary: RunSummary,
}

/// What Settings → Dependabot shows.
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DependabotStatus {
    /// The newest successful run, whose report is shown.
    pub last_ok: Option<RunView>,
    /// The newest run of any outcome, when it is newer than `last_ok`.
    pub last_attempt: Option<RunView>,
    /// RFC 3339 UTC; None means "on the next online check".
    pub next_due_at: Option<String>,
    pub running: bool,
}

/// Payload of `agents://dependabot`.
#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "agents://dependabot")]
#[serde(rename_all = "camelCase")]
pub struct DependabotFired {
    pub status: String,
    /// "Dependabot · 4 PRs and 2 alerts across 3 repos"
    pub summary: String,
}
