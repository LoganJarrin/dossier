//! Pure parsing of gh's CI answers, shared by the PR poller, the CI failures
//! watch and help requests: workflow runs, PR checks, PR state, and the
//! overall CI state they add up to.

use std::fmt;
use std::str::FromStr;

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use serde::{Deserialize, Serialize};

use crate::core::error::{AppError, AppResult};

/// One CI check or workflow run, normalised to a gh `bucket`:
/// `pass`, `fail`, `pending`, `skipping` or `cancel`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub name: String,
    pub bucket: String,
    pub link: String,
}

/// One workflow run from `gh run list --json RUN_FIELDS`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RunRow {
    #[serde(default)]
    pub database_id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub display_title: String,
    #[serde(default)]
    pub head_branch: String,
    #[serde(default)]
    pub head_sha: String,
    #[serde(default)]
    pub event: String,
    #[serde(default)]
    pub conclusion: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub workflow_name: String,
}

impl RunRow {
    pub fn workflow(&self) -> &str {
        if self.workflow_name.is_empty() { &self.name } else { &self.workflow_name }
    }
}

/// Fields asked of `gh run list`.
pub const RUN_FIELDS: &str = "databaseId,name,displayTitle,headBranch,headSha,event,conclusion,status,url,createdAt,workflowName";

/// Runs with a usable id, in gh's order (newest first).
pub fn parse_runs(json: &str) -> AppResult<Vec<RunRow>> {
    let text = json.trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<RunRow> = serde_json::from_str(text)
        .map_err(|e| AppError::External(format!("gh run list returned an unexpected answer: {e}")))?;
    Ok(rows.into_iter().filter(|r| r.database_id > 0).collect())
}

fn bucket_from_state(state: &str) -> &'static str {
    match state.to_ascii_uppercase().as_str() {
        "SUCCESS" | "PASS" => "pass",
        "FAILURE" | "FAIL" | "ERROR" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE" => "fail",
        "CANCELLED" | "CANCEL" => "cancel",
        "SKIPPED" | "NEUTRAL" | "SKIPPING" => "skipping",
        _ => "pending",
    }
}

/// The latest run per workflow (runs newest first), as checks.
pub fn checks_from_runs(runs: &[RunRow]) -> Vec<Check> {
    let mut out: Vec<Check> = Vec::new();
    for r in runs {
        let name = r.workflow();
        if out.iter().any(|c| c.name == name) {
            continue;
        }
        let bucket = if r.status != "completed" { "pending" } else { bucket_from_state(&r.conclusion) };
        out.push(Check { name: name.to_string(), bucket: bucket.to_string(), link: r.url.clone() });
    }
    out
}

#[derive(Deserialize)]
struct GhCheck {
    #[serde(default)]
    name: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    bucket: String,
    #[serde(default)]
    link: String,
}

/// `gh pr checks --json name,state,link,bucket` → checks. None when not JSON.
pub fn parse_checks(json: &str) -> Option<Vec<Check>> {
    let items: Vec<GhCheck> = serde_json::from_str(json.trim()).ok()?;
    Some(
        items
            .into_iter()
            .map(|c| {
                let bucket = if c.bucket.is_empty() { bucket_from_state(&c.state).to_string() } else { c.bucket };
                Check { name: c.name, bucket, link: c.link }
            })
            .collect(),
    )
}

#[derive(Deserialize)]
struct GhPrState {
    #[serde(default)]
    state: String,
}

/// `gh pr view --json state` → `open`, `merged` or `closed`.
pub fn parse_pr_state(json: &str) -> Option<String> {
    let v: GhPrState = serde_json::from_str(json.trim()).ok()?;
    match v.state.to_ascii_uppercase().as_str() {
        "OPEN" => Some("open".into()),
        "MERGED" => Some("merged".into()),
        "CLOSED" => Some("closed".into()),
        _ => None,
    }
}

#[derive(Deserialize)]
struct GhPrHead {
    #[serde(default, rename = "headRefOid")]
    head_ref_oid: String,
}

/// `gh pr view --json headRefOid` → the head commit's full SHA. None unless it
/// is 40 hex digits, since it goes straight into `--match-head-commit`.
pub fn parse_head_sha(json: &str) -> Option<String> {
    let v: GhPrHead = serde_json::from_str(json.trim()).ok()?;
    let sha = v.head_ref_oid.trim();
    (sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit())).then(|| sha.to_ascii_lowercase())
}

/// What a thread's checks add up to, as stored in `agents_thread_merge.ci_state`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum CiState {
    /// No checks reported (the repo has no CI, or nothing ran yet).
    None,
    Pending,
    Pass,
    Fail,
}

impl CiState {
    pub fn as_str(self) -> &'static str {
        match self {
            CiState::None => "none",
            CiState::Pending => "pending",
            CiState::Pass => "pass",
            CiState::Fail => "fail",
        }
    }
}

impl fmt::Display for CiState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for CiState {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        Ok(match s {
            "none" => CiState::None,
            "pending" => CiState::Pending,
            "pass" => CiState::Pass,
            "fail" => CiState::Fail,
            _ => return Err(()),
        })
    }
}

impl FromSql for CiState {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        v.as_str()?.parse().map_err(|()| FromSqlError::InvalidType)
    }
}

impl ToSql for CiState {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(self.as_str()))
    }
}

pub fn ci_state(checks: &[Check]) -> CiState {
    if checks.is_empty() {
        CiState::None
    } else if checks.iter().any(|c| c.bucket == "fail" || c.bucket == "cancel") {
        CiState::Fail
    } else if checks.iter().any(|c| c.bucket == "pending") {
        CiState::Pending
    } else {
        CiState::Pass
    }
}

pub fn failing(checks: &[Check]) -> Vec<Check> {
    checks.iter().filter(|c| c.bucket == "fail" || c.bucket == "cancel").cloned().collect()
}

/// Actions run id from a check link (`…/actions/runs/<id>/job/<job>`).
pub fn run_id_from_link(link: &str) -> Option<i64> {
    let (_, rest) = link.split_once("/actions/runs/")?;
    rest.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()
}

/// Distinct run ids of the failing checks, at most `max`.
pub fn failing_run_ids(checks: &[Check], max: usize) -> Vec<i64> {
    let mut ids: Vec<i64> = Vec::new();
    for id in failing(checks).iter().filter_map(|c| run_id_from_link(&c.link)) {
        if !ids.contains(&id) && ids.len() < max {
            ids.push(id);
        }
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gh_run_list() {
        let json = r#"[
          {"databaseId": 42, "name": "CI", "displayTitle": "fix: login", "headBranch": "main", "headSha": "abc123def",
           "event": "push", "conclusion": "failure", "status": "completed",
           "url": "https://github.com/o/r/actions/runs/42", "createdAt": "2026-10-20T10:00:00Z", "workflowName": "CI"},
          {"databaseId": 0, "name": "broken"},
          {"databaseId": 43, "status": "in_progress", "conclusion": ""}
        ]"#;
        let runs = parse_runs(json).unwrap();
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].database_id, 42);
        assert_eq!(runs[0].head_branch, "main");
        assert_eq!(runs[0].workflow_name, "CI");
        assert_eq!(runs[1].status, "in_progress");
    }

    #[test]
    fn empty_and_bad_run_lists() {
        assert!(parse_runs("").unwrap().is_empty());
        assert!(parse_runs("[]").unwrap().is_empty());
        assert!(parse_runs("not json").is_err());
    }

    #[test]
    fn runs_keep_latest_per_workflow() {
        let json = r#"[{"databaseId":3,"workflowName":"CI","status":"completed","conclusion":"failure","url":"u1"},
                       {"databaseId":2,"workflowName":"CI","status":"completed","conclusion":"success","url":"u0"},
                       {"databaseId":1,"name":"Deploy","status":"in_progress","conclusion":"","url":"u2"}]"#;
        let v = checks_from_runs(&parse_runs(json).unwrap());
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].bucket.as_str(), v[0].link.as_str()), ("fail", "u1"));
        assert_eq!((v[1].name.as_str(), v[1].bucket.as_str()), ("Deploy", "pending"));
    }

    #[test]
    fn checks_and_state() {
        let json = r#"[{"name":"build","state":"SUCCESS","bucket":"pass","link":"https://github.com/o/r/actions/runs/11/job/1"},
                       {"name":"test","state":"FAILURE","bucket":"fail","link":"https://github.com/o/r/actions/runs/12/job/2"},
                       {"name":"lint","state":"IN_PROGRESS","link":""}]"#;
        let v = parse_checks(json).unwrap();
        assert_eq!(v[2].bucket, "pending");
        assert_eq!(ci_state(&v), CiState::Fail);
        assert_eq!(failing_run_ids(&v, 3), vec![12]);
        assert_eq!(ci_state(&v[..1]), CiState::Pass);
        assert_eq!(ci_state(&[v[0].clone(), v[2].clone()]), CiState::Pending);
        assert_eq!(ci_state(&[]), CiState::None);
        assert!(parse_checks("no checks reported").is_none());
    }

    #[test]
    fn ci_states_keep_their_wire_strings() {
        let all = [CiState::None, CiState::Pending, CiState::Pass, CiState::Fail];
        let wire = ["none", "pending", "pass", "fail"];
        assert_eq!(serde_json::to_value(all).unwrap(), serde_json::json!(wire));
        for (state, s) in all.into_iter().zip(wire) {
            assert_eq!(state.as_str(), s);
            assert_eq!(s.parse::<CiState>(), Ok(state));
        }
        assert!("green".parse::<CiState>().is_err());
    }

    #[test]
    fn pr_state_json() {
        assert_eq!(parse_pr_state(r#"{"state":"MERGED"}"#).as_deref(), Some("merged"));
        assert_eq!(parse_pr_state(r#"{"state":"OPEN"}"#).as_deref(), Some("open"));
        assert!(parse_pr_state("nope").is_none());
    }

    #[test]
    fn head_sha_json() {
        let sha = "0123456789abcdef0123456789ABCDEF01234567";
        assert_eq!(parse_head_sha(&format!(r#"{{"headRefOid":"{sha}"}}"#)).as_deref(), Some("0123456789abcdef0123456789abcdef01234567"));
        assert!(parse_head_sha(r#"{"headRefOid":"abc123"}"#).is_none());
        assert!(parse_head_sha(r#"{"headRefOid":"--admin0123456789abcdef0123456789abcdef0"}"#).is_none());
        assert!(parse_head_sha(r#"{}"#).is_none());
        assert!(parse_head_sha("nope").is_none());
    }

    #[test]
    fn run_ids_from_links() {
        assert_eq!(run_id_from_link("https://github.com/o/r/actions/runs/987/job/1"), Some(987));
        assert_eq!(run_id_from_link("https://example.com"), None);
    }
}
