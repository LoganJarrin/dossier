//! Writes the Dossier HTTP hook into `~/.claude/settings.json`, only when the
//! user asks. Existing hooks are preserved and the file is backed up first.

use std::path::PathBuf;

use serde::Serialize;
use serde_json::{json, Value};
use tauri::State;

use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;
use crate::core::AppState;

use super::AgentsState;

pub const HOOK_EVENTS: &[&str] = &["Stop", "SessionEnd", "Notification", "PermissionRequest"];

pub fn settings_path() -> AppResult<PathBuf> {
    dirs::home_dir().map(|h| h.join(".claude").join("settings.json")).ok_or_else(|| AppError::Internal("no home directory".into()))
}

fn is_dossier_hook(h: &Value) -> bool {
    h["type"] == "http" && h["url"].as_str().map(|u| u.starts_with("http://127.0.0.1:") && u.contains("/hooks/")).unwrap_or(false)
}

/// Merge the Dossier hook into an existing settings document. Each event gets
/// one matcher-less group containing the HTTP hook; earlier Dossier URLs
/// (old ports) are replaced, everything else is left untouched.
pub fn merge_hooks(existing: &Value, url: &str) -> Value {
    let mut root = if existing.is_object() { existing.clone() } else { json!({}) };
    let hooks = root.as_object_mut().unwrap().entry("hooks").or_insert_with(|| json!({}));
    if !hooks.is_object() {
        *hooks = json!({});
    }
    for event in HOOK_EVENTS {
        let groups = hooks.as_object_mut().unwrap().entry(*event).or_insert_with(|| json!([]));
        if !groups.is_array() {
            *groups = json!([]);
        }
        let arr = groups.as_array_mut().unwrap();
        for g in arr.iter_mut() {
            if let Some(list) = g["hooks"].as_array_mut() {
                list.retain(|h| !is_dossier_hook(h));
            }
        }
        arr.retain(|g| g["hooks"].as_array().map(|l| !l.is_empty()).unwrap_or(true));
        arr.push(json!({ "hooks": [{ "type": "http", "url": url }] }));
    }
    root
}

pub fn has_hook(existing: &Value, url: &str) -> bool {
    HOOK_EVENTS.iter().all(|ev| {
        existing["hooks"][ev]
            .as_array()
            .map(|groups| groups.iter().any(|g| g["hooks"].as_array().map(|l| l.iter().any(|h| h["url"] == url)).unwrap_or(false)))
            .unwrap_or(false)
    })
}

fn read_settings(path: &PathBuf) -> AppResult<Value> {
    match std::fs::read_to_string(path) {
        Ok(s) if s.trim().is_empty() => Ok(json!({})),
        Ok(s) => serde_json::from_str(&s).map_err(|e| AppError::Invalid(format!("{} is not valid JSON: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(e.into()),
    }
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct HooksPreview {
    pub path: String,
    pub url: String,
    pub installed: bool,
    pub merged_json: String,
}

fn current_url(agents: &AgentsState) -> AppResult<String> {
    agents.hooks.lock().ok().and_then(|h| h.as_ref().map(|i| i.url())).ok_or_else(|| AppError::External("the hooks listener is not running".into()))
}

#[tauri::command]
#[specta::specta]
pub async fn agents_hooks_preview(agents: State<'_, AgentsState>) -> AppResult<HooksPreview> {
    let url = current_url(&agents)?;
    let path = settings_path()?;
    let existing = tokio::task::spawn_blocking({ let p = path.clone(); move || read_settings(&p) }).await??;
    let merged = merge_hooks(&existing, &url);
    Ok(HooksPreview {
        path: path.to_string_lossy().to_string(),
        installed: has_hook(&existing, &url),
        url,
        merged_json: serde_json::to_string_pretty(&merged)?,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn agents_hooks_install(state: State<'_, AppState>, agents: State<'_, AgentsState>) -> AppResult<HooksPreview> {
    let url = current_url(&agents)?;
    let path = settings_path()?;
    let p = path.clone();
    let u = url.clone();
    let merged = tokio::task::spawn_blocking(move || -> AppResult<Value> {
        let existing = read_settings(&p)?;
        let merged = merge_hooks(&existing, &u);
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        if p.exists() {
            let stamp = now_rfc3339().replace([':', '.'], "-");
            std::fs::copy(&p, p.with_extension(format!("json.bak-{stamp}")))?;
        }
        let tmp = p.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(&merged)?)?;
        std::fs::rename(&tmp, &p)?;
        Ok(merged)
    })
    .await??;
    state.db.call(|c| crate::core::settings::put(c, "agents.hooks.installedAt", &json!(now_rfc3339()))).await?;
    Ok(HooksPreview { path: path.to_string_lossy().to_string(), installed: true, url, merged_json: serde_json::to_string_pretty(&merged)? })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_preserves_existing_and_replaces_old_dossier_url() {
        let existing = json!({
            "permissions": { "allow": ["Bash(ls)"] },
            "hooks": {
                "Stop": [
                    { "matcher": "", "hooks": [{ "type": "command", "command": "echo hi" }] },
                    { "hooks": [{ "type": "http", "url": "http://127.0.0.1:1111/hooks/old" }] }
                ]
            }
        });
        let m = merge_hooks(&existing, "http://127.0.0.1:2222/hooks/new");
        assert_eq!(m["permissions"]["allow"][0], "Bash(ls)");
        let stop = m["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 2);
        assert_eq!(stop[0]["hooks"][0]["command"], "echo hi");
        assert_eq!(stop[1]["hooks"][0]["url"], "http://127.0.0.1:2222/hooks/new");
        assert!(has_hook(&m, "http://127.0.0.1:2222/hooks/new"));
        assert!(!has_hook(&existing, "http://127.0.0.1:2222/hooks/new"));
        assert!(m["hooks"]["PermissionRequest"].is_array());
        assert!(merge_hooks(&Value::Null, "u")["hooks"]["Stop"].is_array());
    }
}
