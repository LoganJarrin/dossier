//! Threads from GitHub issues: the repo's open issues for a picker, and a
//! thread started from one, whose first prompt is the issue
//! ("Fix #<n>: <title>" and its body, capped) and which remembers the issue
//! so its pull request body says "Closes #<n>".

use std::path::Path;

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

use super::gh::{self, argv, GH_TIMEOUT};
use super::github_store;
use super::model::Thread;
use super::routing::ModelChoice;
use super::store;
use super::threads::{self, StartInput};
use super::AgentsState;

pub const LIST_LIMIT: &str = "50";
/// Bytes of an issue body that go into the prompt.
pub const BODY_BYTES: usize = 8 * 1024;
const FIELDS: &str = "number,title,body,labels,url";

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub number: i64,
    pub title: String,
    pub body: String,
    pub labels: Vec<String>,
    pub url: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawLabel {
    name: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawIssue {
    number: i64,
    title: String,
    body: Option<String>,
    labels: Vec<RawLabel>,
    url: String,
    state: String,
}

impl RawIssue {
    fn into_issue(self) -> Issue {
        Issue {
            number: self.number,
            title: self.title,
            body: cut_bytes(self.body.as_deref().unwrap_or_default(), BODY_BYTES).to_string(),
            labels: self.labels.into_iter().map(|l| l.name).filter(|n| !n.is_empty()).collect(),
            url: self.url,
        }
    }
}

fn unexpected(e: impl std::fmt::Display) -> AppError {
    AppError::External(format!("gh returned an unexpected issue answer: {e}"))
}

/// `gh issue list --json number,title,body,labels,url`.
pub fn parse_issues(json: &str) -> AppResult<Vec<Issue>> {
    let text = json.trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<RawIssue> = serde_json::from_str(text).map_err(unexpected)?;
    Ok(rows.into_iter().filter(|r| r.number > 0).map(RawIssue::into_issue).collect())
}

/// `gh issue view --json number,title,body,labels,url,state` → the issue and
/// whether it is open.
pub fn parse_issue(json: &str) -> AppResult<(Issue, bool)> {
    let raw: RawIssue = serde_json::from_str(json.trim()).map_err(unexpected)?;
    if raw.number <= 0 {
        return Err(unexpected("no issue number"));
    }
    let open = raw.state.eq_ignore_ascii_case("open");
    Ok((raw.into_issue(), open))
}

fn cut_bytes(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// The first prompt of a thread started from an issue.
pub fn issue_prompt(number: i64, title: &str, body: &str) -> String {
    let title = title.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("(untitled issue)");
    let body = cut_bytes(body.trim(), BODY_BYTES).trim_end();
    if body.is_empty() { format!("Fix #{number}: {title}") } else { format!("Fix #{number}: {title}\n\n{body}") }
}

/// The PR body with "Closes #<n>" for a thread started from an issue.
pub fn with_closes(body: &str, issue: Option<i64>) -> String {
    match issue {
        Some(n) if n > 0 => format!("{}\n\nCloses #{n}\n", body.trim_end()),
        _ => body.to_string(),
    }
}

async fn slug_of(state: &AppState, repo_id: i64) -> AppResult<String> {
    let repo = state.db.call(move |c| store::get_repo(c, repo_id)).await?;
    gh::require_slug(repo.remote.as_deref())
}

/// The repository's open issues, newest first, at most 50.
#[tauri::command]
#[specta::specta]
pub async fn agents_issues_list(state: State<'_, AppState>, repo_id: i64) -> AppResult<Vec<Issue>> {
    let slug = slug_of(&state, repo_id).await?;
    let args = argv(&["issue", "list", "--repo", &slug, "--state", "open", "--limit", LIST_LIMIT, "--json", FIELDS]);
    parse_issues(&gh::gh(Path::new("/"), &args, GH_TIMEOUT).await?)
}

#[derive(Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct IssueStartInput {
    pub repo_id: i64,
    pub number: i64,
    pub model: ModelChoice,
    pub permission_mode: String,
    #[serde(default)]
    pub effort: Option<String>,
}

/// Start a thread on an open issue, read fresh from GitHub.
#[tauri::command]
#[specta::specta]
pub async fn agents_thread_start_from_issue(state: State<'_, AppState>, agents: State<'_, AgentsState>, input: IssueStartInput) -> AppResult<Thread> {
    if input.number <= 0 {
        return Err(AppError::invalid("that is not an issue number"));
    }
    let slug = slug_of(&state, input.repo_id).await?;
    let n = input.number.to_string();
    let out = gh::gh(Path::new("/"), &argv(&["issue", "view", &n, "--repo", &slug, "--json", "number,title,body,labels,url,state"]), GH_TIMEOUT).await?;
    let (issue, open) = parse_issue(&out)?;
    if !open {
        return Err(AppError::invalid(format!("issue #{} is closed", issue.number)));
    }
    let start = StartInput {
        repo_id: input.repo_id,
        prompt: issue_prompt(issue.number, &issue.title, &issue.body),
        model: input.model,
        permission_mode: input.permission_mode,
        worktree_path: None,
        title: None,
        effort: input.effort,
        attachments: Vec::new(),
        base_ref: None,
    };
    let thread = threads::start_thread(&agents.app, &state.db, &agents.supervisor, start).await?;
    let (tid, number) = (thread.id.clone(), issue.number);
    state.db.call(move |c| github_store::set_issue(c, &tid, number)).await?;
    Ok(thread)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"[
      {"body":"Steps:\n1. open settings\n2. crash","labels":[{"id":"LA_1","name":"bug","description":"","color":"d73a4a"}],"number":42,"title":"Settings page crashes","url":"https://github.com/o/r/issues/42"},
      {"body":null,"labels":[],"number":7,"title":"Add dark mode","url":"https://github.com/o/r/issues/7"}
    ]"#;

    #[test]
    fn issues_parse_from_gh() {
        let v = parse_issues(LIST).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].number, v[0].labels.clone()), (42, vec!["bug".to_string()]));
        assert_eq!(v[1].body, "", "a null body is empty");
        assert!(parse_issues("").unwrap().is_empty());
        assert!(parse_issues("{oops").is_err());
        let (one, open) = parse_issue(r#"{"number":42,"title":"T","body":"B","labels":[],"url":"u","state":"OPEN"}"#).unwrap();
        assert!(open && one.number == 42);
        assert!(!parse_issue(r#"{"number":3,"title":"T","body":"","labels":[],"url":"u","state":"CLOSED"}"#).unwrap().1);
    }

    #[test]
    fn issue_prompt_shape_and_cap() {
        assert_eq!(issue_prompt(42, "Settings page crashes", "Steps:\n1. open settings\n"), "Fix #42: Settings page crashes\n\nSteps:\n1. open settings");
        assert_eq!(issue_prompt(7, "  Add dark mode \nmore", ""), "Fix #7: Add dark mode");
        let long = issue_prompt(1, "T", &"é".repeat(10_000));
        assert!(long.len() <= "Fix #1: T\n\n".len() + BODY_BYTES);
        assert!(long.is_char_boundary(long.len()));
    }

    #[test]
    fn pr_body_closes_the_issue() {
        assert_eq!(with_closes("## Summary\n\nDone.\n", Some(42)), "## Summary\n\nDone.\n\nCloses #42\n");
        assert_eq!(with_closes("body", None), "body");
    }
}
