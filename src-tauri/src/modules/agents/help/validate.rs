//! Pure validation of `request_help` tool arguments. Everything an agent
//! sends is untrusted: text is length-capped and stripped of control
//! characters and is only ever shown or quoted; the only values Dossier acts
//! on are the action and, for `github_read`, a GitHub API path checked
//! against an allowlist for the thread's own repository or a numeric run id.

use serde_json::{json, Value};

use super::model::{Action, NewRequest};

pub const MAX_REASON: usize = 2000;
pub const MAX_DETAILS: usize = 4000;
pub const MAX_API_PATH: usize = 300;
const MAX_QUERY_KEY: usize = 30;
const MAX_QUERY_VALUE: usize = 100;
/// GitHub run ids are well below this.
const MAX_RUN_ID: i64 = 1_000_000_000_000_000;

/// Read-only sections under `repos/<owner>/<repo>/` an agent may read.
pub const API_SECTIONS: &[&str] = &[
    "actions/runs",
    "actions/jobs",
    "actions/workflows",
    "pulls",
    "issues",
    "commits",
    "check-runs",
    "check-suites",
    "deployments",
    "contents",
    "branches",
    "compare",
    "releases",
];

/// Drop control characters except newlines and tabs, trim, and refuse text
/// over `max` characters.
pub fn clean_text(raw: &str, max: usize, what: &str) -> Result<String, String> {
    let cleaned: String = raw.chars().filter(|c| !c.is_control() || *c == '\n' || *c == '\t').collect();
    let cleaned = cleaned.trim().to_string();
    if cleaned.chars().count() > max {
        return Err(format!("`{what}` is longer than {max} characters; shorten it and call request_help again."));
    }
    Ok(cleaned)
}

fn action_list() -> String {
    super::model::ALL_ACTIONS.iter().map(|a| a.as_str()).collect::<Vec<_>>().join(", ")
}

/// Parse the tool's `arguments`. `slug` is the thread's GitHub `owner/name`
/// (needed for `github_read`).
pub fn parse_args(args: &Value, slug: Option<&str>) -> Result<NewRequest, String> {
    let raw_action = args["action"].as_str().unwrap_or("");
    let action: Action = raw_action.parse().map_err(|()| format!("`action` must be one of: {}.", action_list()))?;
    let reason = clean_text(args["reason"].as_str().unwrap_or(""), MAX_REASON, "reason")?;
    if reason.is_empty() {
        return Err("`reason` is required: say what you need and why.".into());
    }
    let details = clean_text(args["details"].as_str().unwrap_or(""), MAX_DETAILS, "details")?;
    let params = match action {
        Action::GithubRead => github_params(args, slug)?,
        _ => json!({}),
    };
    Ok(NewRequest { action, reason, details, params })
}

fn github_params(args: &Value, slug: Option<&str>) -> Result<Value, String> {
    let slug = slug.ok_or("This repository has no GitHub remote registered in Dossier, so github_read cannot be used.")?;
    let path = args["api_path"].as_str().map(str::trim).filter(|p| !p.is_empty());
    let run = &args["run_id"];
    match (path, run.is_null()) {
        (Some(_), false) => Err("github_read takes either `api_path` or `run_id`, not both.".into()),
        (Some(p), true) => Ok(json!({ "api_path": check_api_path(p, slug)? })),
        (None, false) => Ok(json!({ "run_id": check_run_id(run)? })),
        (None, true) => Err("github_read needs `api_path` (a GET path under repos/<owner>/<repo>/) or `run_id` (a workflow run id).".into()),
    }
}

/// A positive workflow run id, given as a number or a string of digits.
pub fn check_run_id(v: &Value) -> Result<i64, String> {
    let id = match v {
        Value::Number(n) => n.as_i64(),
        Value::String(s) if !s.is_empty() && s.len() <= 19 && s.chars().all(|c| c.is_ascii_digit()) => s.parse().ok(),
        _ => None,
    };
    id.filter(|n| *n > 0 && *n < MAX_RUN_ID).ok_or_else(|| "`run_id` must be a positive workflow run id.".to_string())
}

fn path_char_ok(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/')
}

fn query_ok(query: &str) -> bool {
    !query.is_empty()
        && query.split('&').all(|pair| {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            !k.is_empty()
                && k.len() <= MAX_QUERY_KEY
                && k.chars().all(|c| c.is_ascii_lowercase() || c == '_')
                && v.len() <= MAX_QUERY_VALUE
                && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | ':' | ','))
        })
}

/// Check a GitHub REST path for a GET on the thread's own repository and
/// return it normalised (`repos/<slug>/<section>…[?query]`, no leading `/`).
pub fn check_api_path(raw: &str, slug: &str) -> Result<String, String> {
    let bad = |why: &str| -> Result<String, String> {
        Err(format!("`api_path` {why}. Use a GET path such as repos/{slug}/actions/runs?branch=<branch>&per_page=5."))
    };
    let p = raw.trim();
    let p = p.strip_prefix('/').unwrap_or(p);
    if p.is_empty() || p.len() > MAX_API_PATH {
        return bad("is empty or too long");
    }
    let (path, query) = match p.split_once('?') {
        Some((a, q)) => (a, Some(q)),
        None => (p, None),
    };
    if !path.chars().all(path_char_ok) || path.contains("..") || path.contains("//") || path.ends_with('/') {
        return bad("has characters or segments Dossier does not allow");
    }
    if query.is_some_and(|q| !query_ok(q)) {
        return bad("has a query Dossier does not allow (lowercase keys, plain values, joined with &)");
    }
    let prefix = format!("repos/{slug}/");
    if path.len() <= prefix.len() || !path[..prefix.len()].eq_ignore_ascii_case(&prefix) {
        return bad(format!("must start with repos/{slug}/ (this thread's repository)").as_str());
    }
    let rest = &path[prefix.len()..];
    let section_ok = API_SECTIONS.iter().any(|s| rest == *s || rest.starts_with(&format!("{s}/")));
    if !section_ok {
        return bad(format!("must read one of: {}", API_SECTIONS.join(", ")).as_str());
    }
    Ok(match query {
        Some(q) => format!("{prefix}{rest}?{q}"),
        None => format!("{prefix}{rest}"),
    })
}

#[cfg(test)]
#[path = "validate_tests.rs"]
mod tests;
