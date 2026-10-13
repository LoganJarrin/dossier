//! Mail automation rules and the rows the UI reads.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use rusqlite::Row;
use serde::{Deserialize, Serialize};

use crate::modules::agents::routing::ModelChoice;

/// Which notifications a rule reads, as stored in `agents_mail_rules.kind`:
/// Sentry and Vercel emails have their facts extracted; any other sender is
/// generic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum AutomationKind {
    Sentry,
    Vercel,
    Generic,
}

impl AutomationKind {
    pub fn as_str(self) -> &'static str {
        match self {
            AutomationKind::Sentry => "sentry",
            AutomationKind::Vercel => "vercel",
            AutomationKind::Generic => "generic",
        }
    }
}

impl fmt::Display for AutomationKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for AutomationKind {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        Ok(match s {
            "sentry" => AutomationKind::Sentry,
            "vercel" => AutomationKind::Vercel,
            "generic" => AutomationKind::Generic,
            _ => return Err(()),
        })
    }
}

impl FromSql for AutomationKind {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        v.as_str()?.parse().map_err(|()| FromSqlError::InvalidType)
    }
}

impl ToSql for AutomationKind {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(self.as_str()))
    }
}

/// A rule: mail from these senders (optionally with a matching subject) in
/// this account goes to one long-lived agent thread per repository.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: i64,
    pub enabled: bool,
    pub name: String,
    /// Only this Gmail account; `None` = any connected account.
    pub account: Option<String>,
    /// Lowercased addresses or domains (a domain covers its subdomains).
    pub senders: Vec<String>,
    pub subject_regex: Option<String>,
    pub kind: AutomationKind,
    pub repo_id: Option<i64>,
    /// Vercel project name → repo id; projects not listed use `repo_id`.
    pub project_repos: BTreeMap<String, i64>,
    pub thread_title: String,
    pub model: ModelChoice,
    pub last_triggered: Option<String>,
    pub last_error: Option<String>,
}

pub const RULE_COLS: &str = "id, enabled, name, account, senders_json, subject_regex, kind, repo_id,
    project_repos_json, thread_title, model, last_triggered, last_error";

pub fn rule_from_row(r: &Row) -> rusqlite::Result<Rule> {
    let senders: String = r.get(4)?;
    let projects: String = r.get(8)?;
    Ok(Rule {
        id: r.get(0)?,
        enabled: r.get::<_, i64>(1)? != 0,
        name: r.get(2)?,
        account: r.get(3)?,
        senders: serde_json::from_str(&senders).unwrap_or_default(),
        subject_regex: r.get(5)?,
        kind: r.get(6)?,
        repo_id: r.get(7)?,
        project_repos: serde_json::from_str(&projects).unwrap_or_default(),
        thread_title: r.get(9)?,
        model: r.get(10)?,
        last_triggered: r.get(11)?,
        last_error: r.get(12)?,
    })
}

/// What Settings sends to create or edit a rule.
#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RuleInput {
    pub id: Option<i64>,
    pub enabled: bool,
    pub name: String,
    pub account: Option<String>,
    pub senders: Vec<String>,
    pub subject_regex: Option<String>,
    pub kind: AutomationKind,
    pub repo_id: Option<i64>,
    #[serde(default)]
    pub project_repos: BTreeMap<String, i64>,
    pub thread_title: String,
    pub model: ModelChoice,
}

/// The thread a rule keeps for one repository.
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RuleThread {
    pub repo_id: i64,
    pub repo_name: String,
    pub thread_id: String,
    pub title: String,
    pub state: crate::modules::agents::state::ThreadState,
    pub archived: bool,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RuleView {
    #[serde(flatten)]
    pub rule: Rule,
    pub repo_name: Option<String>,
    pub threads: Vec<RuleThread>,
    /// Emails sent to the thread in the last 7 days.
    pub sent_week: i64,
}

/// A Mail row that went to an automation thread (the "sent to" chip).
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SentMark {
    pub account: String,
    pub message_id: String,
    pub rule_name: String,
    pub thread_id: Option<String>,
    pub thread_title: Option<String>,
    /// "sent" or "duplicate" (already covered by an earlier email).
    pub status: String,
}

/// The dry run behind "Test with latest email".
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TestPreview {
    pub found: bool,
    pub subject: Option<String>,
    pub date: Option<String>,
    pub repo_name: Option<String>,
    pub thread_title: String,
    /// True when no live thread exists yet, so the message would start one.
    pub creates_thread: bool,
    pub header: String,
    pub message: String,
    pub note: Option<String>,
}

/// Pushed as `agents://automation` when a rule sends work to a thread.
#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "agents://automation")]
#[serde(rename_all = "camelCase")]
pub struct AutomationFired {
    pub rule_id: i64,
    pub rule_name: String,
    pub repo_name: String,
    pub thread_id: String,
    pub thread_title: String,
    /// "Sentry · 2 new issues in FitnessApp"
    pub summary: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automation_kinds_keep_their_wire_strings() {
        let all = [AutomationKind::Sentry, AutomationKind::Vercel, AutomationKind::Generic];
        let wire = ["sentry", "vercel", "generic"];
        assert_eq!(serde_json::to_value(all).unwrap(), serde_json::json!(wire));
        for (kind, s) in all.into_iter().zip(wire) {
            assert_eq!(kind.as_str(), s);
            assert_eq!(s.parse::<AutomationKind>(), Ok(kind));
        }
        assert!("x".parse::<AutomationKind>().is_err());
        assert!(serde_json::from_str::<AutomationKind>("\"x\"").is_err());
    }

    #[test]
    fn rule_input_refuses_an_unknown_kind_or_model() {
        let input = |kind: &str, model: &str| {
            serde_json::from_value::<RuleInput>(serde_json::json!({
                "id": null, "enabled": false, "name": "n", "account": null, "senders": ["a.com"], "subjectRegex": null,
                "kind": kind, "repoId": null, "threadTitle": "t", "model": model,
            }))
        };
        assert!(input("sentry", "auto").is_ok());
        assert!(input("x", "auto").is_err(), "an unknown kind from Settings never reaches the store");
        assert!(input("sentry", "sonnet").is_err(), "nor a model below Opus");
    }
}
