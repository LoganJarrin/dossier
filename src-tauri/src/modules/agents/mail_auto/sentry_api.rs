//! Read-only Sentry API calls that attach stack traces to a Sentry message.
//! The token stays in Dossier's keychain: agents never see it, they only get
//! the formatted text. Nothing here fails a delivery; problems become a note
//! in the message.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;

use super::matcher::Item;
use super::sentry_trace::{self, Target, MAX_SECTION_CHARS};
use crate::core::error::{AppError, AppResult};
use crate::core::secrets;
use crate::core::http;

pub const SECRET: &str = "integrations.sentry";
const SERVICE: &str = "Sentry";
const DEFAULT_API: &str = "https://sentry.io/api/0";

const INTRO: &str = "Sentry details, fetched by Dossier from the Sentry API (latest event of each issue):";
const NO_TOKEN: &str = "Sentry stack traces are not attached because no Sentry token is saved in Dossier \
(Settings → Connected accounts → Sentry). Work from the email details above and the code; do not try to reach \
Sentry yourself.";

#[derive(Debug, Clone, Deserialize)]
struct OrgLinks {
    #[serde(rename = "regionUrl")]
    region_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct Org {
    slug: String,
    name: Option<String>,
    links: Option<OrgLinks>,
}

impl Org {
    /// "https://us.sentry.io/api/0", so EU organizations work too.
    fn api(&self) -> String {
        self.links
            .as_ref()
            .and_then(|l| l.region_url.as_deref())
            .filter(|u| u.starts_with("https://") && u.contains("sentry.io"))
            .map(|u| format!("{}/api/0", u.trim_end_matches('/')))
            .unwrap_or_else(|| DEFAULT_API.to_string())
    }
}

async fn token() -> AppResult<Option<String>> {
    let t = tokio::task::spawn_blocking(|| secrets::get(SECRET)).await??;
    Ok(t.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()))
}

async fn get(token: &str, url: &str) -> AppResult<Value> {
    http::get_json(SERVICE, http::API.get(url).bearer_auth(token)).await
}

async fn orgs(token: &str) -> AppResult<Vec<Org>> {
    http::get_json(SERVICE, http::API.get(format!("{DEFAULT_API}/organizations/")).bearer_auth(token)).await
}

/// Slugs and ids from emails are checked before they go into a URL.
fn safe(part: &str) -> bool {
    !part.is_empty() && part.len() <= 64 && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The organizations to try for a target: the one its link names, else all.
fn candidates<'a>(orgs: &'a [Org], target: &Target) -> Vec<&'a Org> {
    match target.org.as_deref().and_then(|o| orgs.iter().find(|x| x.slug == o)) {
        Some(org) => vec![org],
        None => orgs.iter().collect(),
    }
}

/// The issue's latest event, trying each candidate organization in turn.
async fn latest_event(token: &str, orgs: &[Org], target: &Target) -> AppResult<Value> {
    let mut last = AppError::External("no Sentry organization is visible to this token".into());
    for org in candidates(orgs, target) {
        if !safe(&org.slug) {
            continue;
        }
        let api = org.api();
        let id = match (&target.issue_id, &target.short_id) {
            (Some(id), _) if safe(id) => id.clone(),
            (_, Some(short)) if safe(short) => {
                match get(token, &format!("{api}/organizations/{}/shortids/{short}/", org.slug)).await {
                    Ok(v) => match v.get("groupId").and_then(|g| g.as_str().map(str::to_string).or_else(|| Some(g.to_string()))) {
                        Some(id) if safe(&id) => id,
                        _ => continue,
                    },
                    Err(e) => {
                        last = e;
                        continue;
                    }
                }
            }
            _ => return Err(AppError::Invalid("the email does not name a Sentry issue Dossier can look up".into())),
        };
        match get(token, &format!("{api}/organizations/{}/issues/{id}/events/latest/", org.slug)).await {
            Ok(v) => return Ok(v),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// The text to add under a Sentry message, or `None` when no email names
/// an issue. Never fails: a missing token or an API error becomes a note.
pub async fn details(items: &[Item], bodies: &HashMap<String, String>) -> Option<String> {
    let targets = sentry_trace::targets(items, bodies);
    if targets.is_empty() {
        return None;
    }
    let token = match token().await {
        Ok(Some(t)) => t,
        Ok(None) => return Some(NO_TOKEN.to_string()),
        Err(e) => return Some(format!("Sentry stack traces are not attached: Dossier could not read its Sentry token ({e}).")),
    };
    let orgs = match orgs(&token).await {
        Ok(o) => o,
        Err(e) => return Some(format!("Sentry stack traces are not attached: {e}.")),
    };
    let mut parts = vec![INTRO.to_string()];
    for target in &targets {
        match latest_event(&token, &orgs, target).await {
            Ok(event) => parts.push(sentry_trace::format_event(&target.label(), &event)),
            Err(e) => {
                log::info!("mail automations: Sentry lookup for {} failed: {e}", target.label());
                parts.push(format!("── {} ──\nDossier could not fetch this issue from Sentry: {e}", target.label()));
            }
        }
    }
    Some(sentry_trace::truncate(&parts.join("\n\n"), MAX_SECTION_CHARS))
}

/// Settings' "Test token": the organizations the saved token can read.
pub async fn check() -> AppResult<String> {
    let token = token().await?.ok_or_else(|| AppError::Invalid("Save a Sentry token first.".into()))?;
    let orgs = orgs(&token).await?;
    if orgs.is_empty() {
        return Err(AppError::Invalid("The token works but can see no Sentry organization. Give it org:read.".into()));
    }
    Ok(orgs.iter().map(|o| o.name.clone().unwrap_or_else(|| o.slug.clone())).collect::<Vec<_>>().join(", "))
}
