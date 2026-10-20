//! Pure parsing of what `gh` prints for the Dependabot check: owners, repos,
//! pull requests and alerts. Text from GitHub is squeezed onto one line and
//! capped, because it ends up in an agent prompt.

use serde_json::Value;

use super::model::{DepAlert, DepPr, ALERTS_DISABLED, ALERTS_FORBIDDEN};
use crate::core::error::{AppError, AppResult};
use crate::modules::agents::gh::repo_slug;

const MAX_TITLE: usize = 200;

/// A GitHub user or organisation login: letters, digits and single hyphens.
pub fn valid_owner(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 39
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// `owner/name` with safe characters only, so it can be an argument and part of an API path.
pub fn valid_slug(s: &str) -> bool {
    match s.split_once('/') {
        Some((owner, _)) => valid_owner(owner) && repo_slug(Some(s)).as_deref() == Some(s),
        None => false,
    }
}

/// One line, no control characters, at most `max` characters.
pub fn clean(s: &str, max: usize) -> String {
    let flat: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let squeezed = flat.split_whitespace().collect::<Vec<_>>().join(" ");
    if squeezed.chars().count() <= max {
        squeezed
    } else {
        format!("{}…", squeezed.chars().take(max).collect::<String>())
    }
}

fn json(stdout: &str, what: &str) -> AppResult<Value> {
    serde_json::from_str(stdout).map_err(|e| AppError::External(format!("gh returned {what} Dossier could not read: {e}")))
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn path_text(v: &Value, path: &[&str]) -> Option<String> {
    let mut cur = v;
    for key in path {
        cur = cur.get(*key)?;
    }
    cur.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

/// `gh org list` prints one login per line.
pub fn parse_orgs(stdout: &str) -> Vec<String> {
    stdout.lines().map(str::trim).filter(|l| valid_owner(l)).map(str::to_string).collect()
}

/// `gh repo list --json nameWithOwner,isArchived,isFork`: active, non-fork repositories.
pub fn parse_repo_list(stdout: &str) -> AppResult<Vec<String>> {
    let v = json(stdout, "a repository list")?;
    let rows = v.as_array().cloned().unwrap_or_default();
    Ok(rows
        .iter()
        .filter(|r| !r.get("isArchived").and_then(Value::as_bool).unwrap_or(false))
        .filter(|r| !r.get("isFork").and_then(Value::as_bool).unwrap_or(false))
        .map(|r| text(r, "nameWithOwner"))
        .filter(|s| valid_slug(s))
        .collect())
}

/// Collapse a `statusCheckRollup` into `passing`, `failing`, `pending` or `none`.
pub fn checks_state(rollup: &[Value]) -> &'static str {
    if rollup.is_empty() {
        return "none";
    }
    let mut pending = false;
    for item in rollup {
        // CheckRun: status + conclusion. StatusContext: state.
        let conclusion = text(item, "conclusion").to_uppercase();
        let state = text(item, "state").to_uppercase();
        let status = text(item, "status").to_uppercase();
        let verdict = if !conclusion.is_empty() { conclusion } else { state };
        match verdict.as_str() {
            "FAILURE" | "ERROR" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "STARTUP_FAILURE" => return "failing",
            "SUCCESS" | "NEUTRAL" | "SKIPPED" => {}
            _ => pending = true,
        }
        if !status.is_empty() && status != "COMPLETED" {
            pending = true;
        }
    }
    if pending { "pending" } else { "passing" }
}

/// `gh pr list --json number,title,url,createdAt,mergeable,statusCheckRollup,headRefName`.
pub fn parse_prs(stdout: &str) -> AppResult<Vec<DepPr>> {
    let v = json(stdout, "a pull request list")?;
    let rows = v.as_array().cloned().unwrap_or_default();
    Ok(rows
        .iter()
        .filter_map(|r| {
            let number = r.get("number").and_then(Value::as_i64)?;
            let rollup = r.get("statusCheckRollup").and_then(Value::as_array).cloned().unwrap_or_default();
            Some(DepPr {
                number,
                title: clean(&text(r, "title"), MAX_TITLE),
                url: text(r, "url"),
                created_at: text(r, "createdAt"),
                mergeable: match text(r, "mergeable").as_str() {
                    "MERGEABLE" => "mergeable",
                    "CONFLICTING" => "conflicting",
                    _ => "unknown",
                }
                .to_string(),
                checks: checks_state(&rollup).to_string(),
                branch: clean(&text(r, "headRefName"), 120),
            })
        })
        .collect())
}

/// `gh api repos/<repo>/dependabot/alerts?state=open`.
pub fn parse_alerts(stdout: &str) -> AppResult<Vec<DepAlert>> {
    let v = json(stdout, "Dependabot alerts")?;
    let rows = v.as_array().cloned().unwrap_or_default();
    Ok(rows
        .iter()
        .filter(|r| text(r, "state").is_empty() || text(r, "state") == "open")
        .filter_map(|r| {
            let number = r.get("number").and_then(Value::as_i64)?;
            let severity = path_text(r, &["security_advisory", "severity"])
                .or_else(|| path_text(r, &["security_vulnerability", "severity"]))
                .unwrap_or_else(|| "unknown".into());
            Some(DepAlert {
                number,
                severity: clean(&severity, 20),
                package: clean(&path_text(r, &["dependency", "package", "name"]).unwrap_or_default(), 120),
                ecosystem: clean(&path_text(r, &["dependency", "package", "ecosystem"]).unwrap_or_default(), 40),
                manifest: clean(&path_text(r, &["dependency", "manifest_path"]).unwrap_or_default(), 200),
                summary: clean(&path_text(r, &["security_advisory", "summary"]).unwrap_or_default(), MAX_TITLE),
                ghsa: path_text(r, &["security_advisory", "ghsa_id"]).map(|s| clean(&s, 40)),
                patched: path_text(r, &["security_vulnerability", "first_patched_version", "identifier"]).map(|s| clean(&s, 60)),
                url: text(r, "html_url"),
            })
        })
        .collect())
}

/// When reading alerts failed: is it "alerts are off / not allowed" (recorded,
/// not an error) or a real failure?
pub fn alerts_unavailable(stderr: &str) -> Option<&'static str> {
    let lower = stderr.to_lowercase();
    if lower.contains("disabled") || lower.contains("http 404") {
        return Some(ALERTS_DISABLED);
    }
    if lower.contains("http 403") || lower.contains("resource not accessible") || lower.contains("must have admin") {
        return Some(ALERTS_FORBIDDEN);
    }
    None
}

/// Settings links for a repository.
pub fn links(slug: &str) -> (String, String) {
    (
        format!("https://github.com/{slug}/pulls?q=is%3Apr+is%3Aopen+author%3Aapp%2Fdependabot"),
        format!("https://github.com/{slug}/security/dependabot"),
    )
}

#[cfg(test)]
#[path = "parse_tests.rs"]
mod tests;
