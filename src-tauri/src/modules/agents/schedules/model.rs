//! Types for scheduled prompts: what Settings sends, what it shows, and the
//! row the engine works from.

use serde::{Deserialize, Serialize};

use super::spec::ScheduleSpec;
use crate::modules::agents::routing::ModelChoice;

/// Where each run's prompt goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// A new thread (and worktree) every run.
    NewThread,
    /// One long-lived thread that gets each run's prompt as a follow-up, kept
    /// like the mail, CI and Dependabot threads.
    Continue,
}

impl Target {
    pub fn as_str(self) -> &'static str {
        match self {
            Target::NewThread => "new_thread",
            Target::Continue => "continue",
        }
    }

    pub fn parse(s: &str) -> Target {
        if s == "continue" { Target::Continue } else { Target::NewThread }
    }
}

/// What a run came to, kept as `last_outcome`.
pub const OUTCOME_STARTED: &str = "started";
pub const OUTCOME_SENT: &str = "sent";
/// Deferred by the inbox (usage pause, long queued prompt); retried.
pub const OUTCOME_WAITING: &str = "waiting";
pub const OUTCOME_SKIPPED: &str = "skipped";
pub const OUTCOME_FAILED: &str = "failed";

/// What Settings sends to create or edit a schedule.
#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleInput {
    /// None creates one.
    pub id: Option<i64>,
    pub name: String,
    pub repo_id: i64,
    pub prompt: String,
    pub spec: ScheduleSpec,
    pub target: Target,
    pub model: ModelChoice,
    /// One of `state::PERMISSION_MODES`.
    pub permission_mode: String,
    /// One of `threads::EFFORTS`; None for the CLI default.
    pub effort: Option<String>,
    pub enabled: bool,
}

/// One schedule as Settings shows it. Instants are RFC 3339 UTC.
#[derive(Debug, Clone, Serialize, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleView {
    pub id: i64,
    pub name: String,
    pub repo_id: i64,
    pub repo_name: String,
    pub prompt: String,
    pub spec: ScheduleSpec,
    pub target: Target,
    pub model: ModelChoice,
    pub permission_mode: String,
    pub effort: Option<String>,
    pub enabled: bool,
    /// None while disabled.
    pub next_run_at: Option<String>,
    /// A deferred run being retried, and when it was due.
    pub pending_due_at: Option<String>,
    pub last_run_at: Option<String>,
    /// `started`, `sent`, `waiting`, `skipped` or `failed`.
    pub last_outcome: Option<String>,
    pub last_note: Option<String>,
    /// The thread the last run went to, while it still exists.
    pub last_thread_id: Option<String>,
    pub last_thread_title: Option<String>,
}
