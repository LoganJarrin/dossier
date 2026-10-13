//! Pure extraction of the facts an agent needs from a Sentry or Vercel
//! notification's subject and snippet, plus the dedupe key that stops one
//! issue or deployment from being sent twice.

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

use super::model::AutomationKind;

/// "FITNESS-IOS-J - App Hang Fully Blocked: …"
static SENTRY_SUBJECT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*([A-Z0-9][A-Z0-9_]*(?:-[A-Z0-9_]+)+)\s+[-–—]\s+(.+?)\s*$").expect("sentry subject"));
/// "4 new alerts since Oct. 11, 2026, 6:26 a.m. UTC"
static SENTRY_DIGEST: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(\d+)\s+new\s+alerts?\b").expect("sentry digest"));
static SENTRY_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"https?://[A-Za-z0-9.-]*sentry\.io/[^\s<>"')]*"#).expect("sentry link"));
static SENTRY_ISSUE_NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/issues/(\d+)").expect("issue number"));

static VERCEL_ENV: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(preview|production)\b").expect("vercel env"));
static VERCEL_STATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(failed|failure|errored|error|canceled|cancelled|ready|succeeded|successful)\b").expect("vercel state")
});
static VERCEL_PROJECT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:for|on|of)\s+([a-z0-9][a-z0-9._-]*)\s*$").expect("vercel project"));
static VERCEL_BRANCH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bbranch[:\s]+`?([A-Za-z0-9._/-]+)`?").expect("vercel branch"));
static VERCEL_COMMIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bcommit[:\s]+`?([0-9a-f]{7,40})\b").expect("vercel commit"));
static VERCEL_DEPLOYMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(dpl_[A-Za-z0-9]{6,})\b").expect("dpl id"));
static VERCEL_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"https?://(?:[A-Za-z0-9-]+\.)*vercel\.(?:com|app)/[^\s<>"')]*"#).expect("vercel link"));

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SentryFacts {
    /// "FITNESS-IOS-J"
    pub short_id: Option<String>,
    /// "fitness-ios" (the short id without its last segment, lowercased).
    pub project: Option<String>,
    pub title: String,
    /// "issue" or "4 new alerts".
    pub alert: String,
    /// Numeric issue id from a link, when the snippet carries one.
    pub issue_id: Option<String>,
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct VercelFacts {
    pub project: Option<String>,
    /// "preview" or "production".
    pub environment: Option<String>,
    /// "failed", "ready" or "canceled".
    pub state: Option<String>,
    pub branch: Option<String>,
    pub commit: Option<String>,
    pub deployment_id: Option<String>,
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Facts {
    Sentry(SentryFacts),
    Vercel(VercelFacts),
    Generic,
}

pub fn sentry(subject: &str, snippet: &str) -> SentryFacts {
    let text = format!("{subject} {snippet}");
    let link = SENTRY_LINK.find(&text).map(|m| m.as_str().trim_end_matches(['.', ',']).to_string());
    let issue_id = link.as_deref().and_then(|l| SENTRY_ISSUE_NUM.captures(l)).map(|c| c[1].to_string());
    let (short_id, rest) = match SENTRY_SUBJECT.captures(subject) {
        Some(c) => (Some(c[1].to_string()), c[2].to_string()),
        None => (None, subject.trim().to_string()),
    };
    let project = short_id.as_deref().and_then(|s| s.rsplit_once('-')).map(|(p, _)| p.to_ascii_lowercase());
    let alert = match SENTRY_DIGEST.captures(&rest) {
        Some(c) => format!("{} new alert{}", &c[1], if &c[1] == "1" { "" } else { "s" }),
        None if rest.to_ascii_lowercase().starts_with("weekly report") => "weekly report".to_string(),
        None => "issue".to_string(),
    };
    SentryFacts { short_id, project, title: rest, alert, issue_id, link }
}

fn normalise_state(raw: &str) -> String {
    match raw.to_ascii_lowercase().as_str() {
        "failed" | "failure" | "errored" | "error" => "failed".into(),
        "canceled" | "cancelled" => "canceled".into(),
        _ => "ready".into(),
    }
}

pub fn vercel(subject: &str, snippet: &str) -> VercelFacts {
    let text = format!("{subject} {snippet}");
    VercelFacts {
        project: VERCEL_PROJECT.captures(subject.trim()).map(|c| c[1].to_ascii_lowercase()),
        environment: VERCEL_ENV.captures(subject).or_else(|| VERCEL_ENV.captures(snippet)).map(|c| c[1].to_ascii_lowercase()),
        state: VERCEL_STATE.captures(subject).or_else(|| VERCEL_STATE.captures(snippet)).map(|c| normalise_state(&c[1])),
        branch: VERCEL_BRANCH.captures(&text).map(|c| c[1].to_string()),
        commit: VERCEL_COMMIT.captures(&text).map(|c| c[1].to_ascii_lowercase()),
        deployment_id: VERCEL_DEPLOYMENT.captures(&text).map(|c| c[1].to_string()),
        link: VERCEL_LINK.find(&text).map(|m| m.as_str().trim_end_matches(['.', ',']).to_string()),
    }
}

pub fn extract(kind: AutomationKind, subject: &str, snippet: &str) -> Facts {
    match kind {
        AutomationKind::Sentry => Facts::Sentry(sentry(subject, snippet)),
        AutomationKind::Vercel => Facts::Vercel(vercel(subject, snippet)),
        AutomationKind::Generic => Facts::Generic,
    }
}

/// Lowercased subject without digits, so "4 new alerts" and "5 new alerts"
/// on one issue share a key.
fn subject_stem(subject: &str) -> String {
    subject.to_lowercase().chars().filter(|c| !c.is_ascii_digit()).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What makes two emails "the same thing": the Sentry issue, the Vercel
/// deployment (or project + environment + state within the hour), else the
/// message itself. `date` is RFC 3339.
pub fn dedupe_key(facts: &Facts, subject: &str, date: &str, message_id: &str) -> String {
    let hour = date.get(..13).unwrap_or(date);
    match facts {
        Facts::Sentry(s) => match (&s.short_id, &s.issue_id) {
            (Some(id), _) => format!("sentry:{id}"),
            (None, Some(n)) => format!("sentry:issue:{n}"),
            (None, None) => format!("sentry:{}:{hour}", subject_stem(subject)),
        },
        Facts::Vercel(v) => {
            let project = v.project.as_deref().unwrap_or("?");
            let env = v.environment.as_deref().unwrap_or("?");
            match (&v.deployment_id, &v.commit) {
                (Some(d), _) => format!("vercel:{project}:{env}:{d}"),
                (None, Some(c)) => format!("vercel:{project}:{env}:{c}"),
                (None, None) => format!("vercel:{project}:{env}:{}:{hour}", v.state.as_deref().unwrap_or("?")),
            }
        }
        Facts::Generic => format!("mail:{message_id}"),
    }
}

#[cfg(test)]
#[path = "extract_tests.rs"]
mod tests;
