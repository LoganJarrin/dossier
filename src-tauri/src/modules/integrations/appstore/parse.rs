//! App Store Connect JSON:API replies → Dossier's structs, read tolerantly
//! from `serde_json::Value` (missing fields become blanks, never errors), and
//! the per-app snapshot built from them. Pure.

use chrono::DateTime;
use serde_json::Value;

use super::model::{AppInfo, AppSnapshot, BuildInfo, VersionInfo};
use super::states;

fn data_array(v: &Value) -> &[Value] {
    v.get("data").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

fn id_of(item: &Value) -> String {
    match item.get("id") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn attr<'a>(item: &'a Value, key: &str) -> Option<&'a str> {
    item.get("attributes")?.get(key)?.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn attr_string(item: &Value, key: &str) -> String {
    attr(item, key).unwrap_or_default().to_string()
}

/// Sort key for ISO dates with any offset; unparsable dates sort last.
fn instant(s: Option<&str>) -> i64 {
    s.and_then(|d| DateTime::parse_from_rfc3339(d).ok()).map_or(i64::MIN, |d| d.timestamp())
}

/// `GET /v1/apps`.
pub fn parse_apps(v: &Value) -> Vec<AppInfo> {
    let mut apps: Vec<AppInfo> = data_array(v)
        .iter()
        .filter(|a| a.get("type").and_then(Value::as_str).is_none_or(|t| t == "apps"))
        .map(|a| AppInfo {
            id: id_of(a),
            name: attr_string(a, "name"),
            bundle_id: attr_string(a, "bundleId"),
            sku: attr_string(a, "sku"),
        })
        .filter(|a| is_app_id(&a.id))
        .collect();
    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    apps
}

/// App Store Connect app ids are numeric (Apple ID), which keeps them safe in URLs.
pub fn is_app_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 20 && id.chars().all(|c| c.is_ascii_digit())
}

/// `GET /v1/apps/{id}/appStoreVersions`, newest first.
pub fn parse_versions(v: &Value) -> Vec<VersionInfo> {
    let mut out: Vec<VersionInfo> = data_array(v)
        .iter()
        .map(|item| VersionInfo {
            id: id_of(item),
            version_string: attr_string(item, "versionString"),
            state: attr(item, "appVersionState").or_else(|| attr(item, "appStoreState")).unwrap_or("").to_string(),
            platform: attr_string(item, "platform"),
            created_date: attr(item, "createdDate").map(str::to_string),
            release_type: attr(item, "releaseType").map(str::to_string),
        })
        .filter(|v| !v.id.is_empty())
        .collect();
    out.sort_by_key(|v| std::cmp::Reverse(instant(v.created_date.as_deref())));
    out
}

/// The marketing version of each included `preReleaseVersions` resource.
fn pre_release_versions(v: &Value) -> Vec<(String, String)> {
    v.get("included")
        .and_then(Value::as_array)
        .map(|inc| {
            inc.iter()
                .filter(|i| i.get("type").and_then(Value::as_str) == Some("preReleaseVersions"))
                .filter_map(|i| Some((id_of(i), attr(i, "version")?.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

/// `GET /v1/builds?filter[app]=…&include=preReleaseVersion`, newest first.
pub fn parse_builds(v: &Value) -> Vec<BuildInfo> {
    let versions = pre_release_versions(v);
    let mut out: Vec<BuildInfo> = data_array(v)
        .iter()
        .map(|item| {
            let pre_id = item
                .get("relationships")
                .and_then(|r| r.get("preReleaseVersion"))
                .and_then(|r| r.get("data"))
                .map(id_of);
            BuildInfo {
                id: id_of(item),
                number: attr_string(item, "version"),
                marketing_version: pre_id
                    .and_then(|pid| versions.iter().find(|(id, _)| *id == pid).map(|(_, ver)| ver.clone())),
                uploaded_date: attr(item, "uploadedDate").map(str::to_string),
                processing_state: attr_string(item, "processingState"),
                expired: item.get("attributes").and_then(|a| a.get("expired")).and_then(Value::as_bool).unwrap_or(false),
            }
        })
        .filter(|b| !b.id.is_empty())
        .collect();
    out.sort_by_key(|b| std::cmp::Reverse(instant(b.uploaded_date.as_deref())));
    out
}

pub fn connect_url(app_id: &str) -> String {
    format!("https://appstoreconnect.apple.com/apps/{app_id}/distribution")
}

/// The sentence shown under a version: Resolution Center for rejections, the
/// version bump once Apple approved it.
pub fn version_note(v: &VersionInfo) -> Option<String> {
    if states::is_rejected(&v.state) {
        return Some(
            "App Review left a message in Resolution Center. Open App Store Connect to read it and reply.".into(),
        );
    }
    if states::is_approved(&v.state) {
        return Some(match states::next_minor(&v.version_string) {
            Some(next) => format!("Approved. Next build should bump MARKETING_VERSION to {next}."),
            None => "Approved.".into(),
        });
    }
    None
}

/// Everything the widget shows for one app.
pub fn snapshot(app: AppInfo, versions: Vec<VersionInfo>, mut builds: Vec<BuildInfo>, checked_at: &str) -> AppSnapshot {
    let version = versions.first().cloned();
    let live_version = versions
        .iter()
        .find(|v| states::is_live(&v.state))
        .filter(|live| version.as_ref().is_some_and(|cur| cur.id != live.id))
        .map(|v| v.version_string.clone());
    builds.truncate(5);
    let latest = builds.first();
    AppSnapshot {
        connect_url: connect_url(&app.id),
        version_label: version.as_ref().map(|v| states::version_label(&v.state)),
        version_tone: version.as_ref().map(|v| states::version_tone(&v.state)).unwrap_or_default(),
        note: version.as_ref().and_then(version_note),
        build_label: latest.map(|b| states::build_label(&b.number, &b.processing_state, b.expired)),
        build_tone: latest.map(|b| states::build_tone(&b.processing_state, b.expired)).unwrap_or_default(),
        live_version,
        version,
        builds,
        app,
        checked_at: checked_at.to_string(),
    }
}

#[cfg(test)]
#[path = "parse_tests.rs"]
mod tests;
