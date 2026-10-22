//! Help request actions, statuses and the row the UI shows.

use std::fmt;
use std::str::FromStr;

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use rusqlite::Row;
use serde::{Deserialize, Serialize};

/// What an agent may ask Dossier (or the owner) to do, as stored in
/// `agents_help_requests.action`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename = "HelpAction")]
#[serde(rename_all = "snake_case")]
pub enum Action {
    PushBranch,
    PreviewDeploy,
    LocalPreview,
    OpenPr,
    GithubRead,
    Question,
    Manual,
}

pub const ALL_ACTIONS: &[Action] = &[
    Action::PushBranch,
    Action::PreviewDeploy,
    Action::LocalPreview,
    Action::OpenPr,
    Action::GithubRead,
    Action::Question,
    Action::Manual,
];

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Action::PushBranch => "push_branch",
            Action::PreviewDeploy => "preview_deploy",
            Action::LocalPreview => "local_preview",
            Action::OpenPr => "open_pr",
            Action::GithubRead => "github_read",
            Action::Question => "question",
            Action::Manual => "manual",
        }
    }

    /// Dossier carries it out itself after approval (the rest are the owner's).
    pub fn executes(self) -> bool {
        !matches!(self, Action::Question | Action::Manual)
    }

    /// The owner may let Dossier approve it without a click (Settings).
    pub fn auto_approvable(self) -> bool {
        matches!(self, Action::GithubRead | Action::PushBranch | Action::PreviewDeploy | Action::LocalPreview)
    }
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Action {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        ALL_ACTIONS.iter().copied().find(|a| a.as_str() == s).ok_or(())
    }
}

impl FromSql for Action {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        v.as_str()?.parse().map_err(|()| FromSqlError::InvalidType)
    }
}

impl ToSql for Action {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(self.as_str()))
    }
}

/// Where a request stands, as stored in `agents_help_requests.status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename = "HelpStatus")]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Pending,
    Approved,
    Running,
    Done,
    Failed,
    Declined,
    Answered,
}

impl Status {
    /// Still needs the owner or Dossier.
    pub const OPEN: &'static [Status] = &[Status::Pending, Status::Approved, Status::Running];
    pub const FINISHED: &'static [Status] = &[Status::Done, Status::Failed, Status::Declined, Status::Answered];

    pub fn as_str(self) -> &'static str {
        match self {
            Status::Pending => "pending",
            Status::Approved => "approved",
            Status::Running => "running",
            Status::Done => "done",
            Status::Failed => "failed",
            Status::Declined => "declined",
            Status::Answered => "answered",
        }
    }

    pub fn is_finished(self) -> bool {
        Status::FINISHED.contains(&self)
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Status {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        Ok(match s {
            "pending" => Status::Pending,
            "approved" => Status::Approved,
            "running" => Status::Running,
            "done" => Status::Done,
            "failed" => Status::Failed,
            "declined" => Status::Declined,
            "answered" => Status::Answered,
            _ => return Err(()),
        })
    }
}

impl FromSql for Status {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        v.as_str()?.parse().map_err(|()| FromSqlError::InvalidType)
    }
}

impl ToSql for Status {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(self.as_str()))
    }
}

/// A validated request from the `request_help` tool. Only these fields are
/// ever used to act; `reason` and `details` are shown, never executed.
#[derive(Debug, Clone, PartialEq)]
pub struct NewRequest {
    pub action: Action,
    pub reason: String,
    pub details: String,
    /// Validated action parameters (github_read only), as JSON.
    pub params: serde_json::Value,
}

/// One request as the UI shows it.
#[derive(Debug, Clone, Serialize, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct HelpRequest {
    pub id: i64,
    pub thread_id: String,
    pub thread_title: String,
    pub repo_name: String,
    pub run_id: Option<i64>,
    pub action: Action,
    pub reason: String,
    pub details: String,
    pub params_json: String,
    pub status: Status,
    pub auto_approved: bool,
    /// The owner's answer or note.
    pub note: Option<String>,
    pub result: Option<String>,
    pub created_at: String,
    pub decided_at: Option<String>,
    pub finished_at: Option<String>,
    pub delivered_at: Option<String>,
}

pub const HELP_SELECT: &str = "SELECT h.id, h.thread_id, t.title, r.name, h.run_id, h.action, h.reason, h.details, h.params_json,
    h.status, h.auto_approved, h.note, h.result, h.created_at, h.decided_at, h.finished_at, h.delivered_at
    FROM agents_help_requests h JOIN agents_threads t ON t.id = h.thread_id JOIN agents_repos r ON r.id = t.repo_id";

pub fn help_from_row(r: &Row) -> rusqlite::Result<HelpRequest> {
    Ok(HelpRequest {
        id: r.get(0)?,
        thread_id: r.get(1)?,
        thread_title: r.get(2)?,
        repo_name: r.get(3)?,
        run_id: r.get(4)?,
        action: r.get(5)?,
        reason: r.get(6)?,
        details: r.get(7)?,
        params_json: r.get(8)?,
        status: r.get(9)?,
        auto_approved: r.get::<_, i64>(10)? != 0,
        note: r.get(11)?,
        result: r.get(12)?,
        created_at: r.get(13)?,
        decided_at: r.get(14)?,
        finished_at: r.get(15)?,
        delivered_at: r.get(16)?,
    })
}

/// Payload of `agents://help-request`.
#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "agents://help-request")]
#[serde(rename_all = "camelCase")]
pub struct HelpEvent {
    pub id: i64,
    pub thread_id: String,
    pub status: Status,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_and_statuses_keep_their_wire_strings() {
        let actions = ["push_branch", "preview_deploy", "local_preview", "open_pr", "github_read", "question", "manual"];
        assert_eq!(serde_json::to_value(ALL_ACTIONS).unwrap(), serde_json::json!(actions));
        for (action, s) in ALL_ACTIONS.iter().zip(actions) {
            assert_eq!(action.as_str(), s);
            assert_eq!(s.parse::<Action>(), Ok(*action));
        }
        assert!("rm -rf".parse::<Action>().is_err());

        let statuses = ["pending", "approved", "running", "done", "failed", "declined", "answered"];
        let all: Vec<Status> = Status::OPEN.iter().chain(Status::FINISHED).copied().collect();
        assert_eq!(serde_json::to_value(&all).unwrap(), serde_json::json!(statuses));
        for (status, s) in all.iter().zip(statuses) {
            assert_eq!(status.as_str(), s);
            assert_eq!(s.parse::<Status>(), Ok(*status));
            assert_eq!(status.is_finished(), !Status::OPEN.contains(status));
        }
        assert!("cancelled".parse::<Status>().is_err());
    }
}
