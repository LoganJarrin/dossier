//! Pure helpers for branch previews: parse GitHub deployment and deployment
//! status JSON (as written by Vercel's GitHub integration), decide whether a
//! deployment is Vercel's, map its newest status to a preview state, and keep
//! only safe https URLs. No I/O here so everything is unit-tested.

use serde::{Deserialize, Serialize};

/// What the Review "Preview" row shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum PreviewState {
    /// No deployment found (not a Vercel repo, or Vercel has not reported yet).
    None,
    /// The branch is not on the remote, so nothing can be built.
    NotPushed,
    Building,
    Ready,
    Failed,
}

#[derive(Debug, Clone, Default, Deserialize, specta::Type)]
pub struct Creator {
    #[serde(default)]
    pub login: String,
}

/// One entry of `GET repos/{o}/{r}/deployments`.
#[derive(Debug, Clone, Default, Deserialize, specta::Type)]
pub struct Deployment {
    pub id: i64,
    #[serde(default)]
    pub sha: String,
    #[serde(default)]
    pub environment: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub creator: Option<Creator>,
}

/// One entry of `GET repos/{o}/{r}/deployments/{id}/statuses`.
#[derive(Debug, Clone, Default, Deserialize, specta::Type)]
pub struct DeployStatus {
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub environment_url: Option<String>,
    #[serde(default)]
    pub target_url: Option<String>,
    #[serde(default)]
    pub log_url: Option<String>,
    #[serde(default)]
    pub created_at: String,
}

pub fn parse_deployments(json: &str) -> Option<Vec<Deployment>> {
    serde_json::from_str(json.trim()).ok()
}

/// Newest status (the API lists newest first), or `Some(None)` when there is none yet.
pub fn parse_newest_status(json: &str) -> Option<Option<DeployStatus>> {
    let v: Vec<DeployStatus> = serde_json::from_str(json.trim()).ok()?;
    Some(v.into_iter().next())
}

/// Vercel's integration creates deployments as `vercel[bot]` with environments
/// named "Preview" / "Production" (or "Preview – <project>" in monorepos).
pub fn is_vercel(d: &Deployment) -> bool {
    let login = d.creator.as_ref().map(|c| c.login.to_ascii_lowercase()).unwrap_or_default();
    let env = d.environment.to_ascii_lowercase();
    login.contains("vercel") || env.starts_with("preview") || env.starts_with("production –") || env.starts_with("production -")
}

/// The deployment to show: the newest Vercel preview, else the newest Vercel one.
pub fn pick_preview(list: &[Deployment]) -> Option<&Deployment> {
    let vercel: Vec<&Deployment> = list.iter().filter(|d| is_vercel(d)).collect();
    fn newest<'a>(v: &[&'a Deployment]) -> Option<&'a Deployment> {
        v.iter().copied().max_by(|a, b| a.created_at.cmp(&b.created_at))
    }
    let previews: Vec<&Deployment> = vercel.iter().copied().filter(|d| d.environment.to_ascii_lowercase().starts_with("preview")).collect();
    newest(&previews).or_else(|| newest(&vercel))
}

/// GitHub deployment status → preview state. `inactive` means a newer
/// deployment replaced it in the same environment; its URL still works.
pub fn state_of(status: Option<&DeployStatus>) -> PreviewState {
    match status.map(|s| s.state.to_ascii_lowercase()) {
        None => PreviewState::Building,
        Some(s) => match s.as_str() {
            "success" | "inactive" => PreviewState::Ready,
            "error" | "failure" => PreviewState::Failed,
            _ => PreviewState::Building,
        },
    }
}

/// Only plain https URLs reach the UI (they are opened in the default browser).
pub fn safe_https(url: Option<&str>) -> Option<String> {
    let u = url?.trim();
    let rest = u.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_ok = !host.is_empty()
        && !host.contains('@')
        && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | ':'));
    let ok = host_ok && u.len() <= 2000 && !u.chars().any(|c| c.is_whitespace() || c.is_control());
    ok.then(|| u.to_string())
}

fn is_vercel_dashboard(url: &str) -> bool {
    let rest = url.strip_prefix("https://").unwrap_or(url);
    let host = rest.split('/').next().unwrap_or("");
    host == "vercel.com" || host.ends_with(".vercel.com")
}

/// The site itself: `environment_url`, else a `target_url` that is not the dashboard.
pub fn preview_url(s: &DeployStatus) -> Option<String> {
    safe_https(s.environment_url.as_deref())
        .or_else(|| safe_https(s.target_url.as_deref()).filter(|u| !is_vercel_dashboard(u)))
}

/// The build log / inspector: `log_url`, else a dashboard `target_url`.
pub fn log_url(s: &DeployStatus) -> Option<String> {
    safe_https(s.log_url.as_deref()).or_else(|| safe_https(s.target_url.as_deref()).filter(|u| is_vercel_dashboard(u)))
}

/// A full 40-character hex commit id.
pub fn is_sha(s: &str) -> bool {
    s.len() == 40 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// `repos/<slug>/deployments?ref=<r>&per_page=<n>`; the caller validated both.
pub fn deployments_path(slug: &str, git_ref: Option<&str>, per_page: u8) -> String {
    match git_ref {
        Some(r) => format!("repos/{slug}/deployments?ref={r}&per_page={per_page}"),
        None => format!("repos/{slug}/deployments?per_page={per_page}"),
    }
}

pub fn statuses_path(slug: &str, id: i64) -> String {
    format!("repos/{slug}/deployments/{id}/statuses?per_page=1")
}

#[cfg(test)]
#[path = "preview_parse_tests.rs"]
mod tests;
