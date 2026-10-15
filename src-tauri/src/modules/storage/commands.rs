//! `storage_*` commands: the page view, a light summary for Home and the
//! status bar, scan / cancel, the cleanup script, reveal and the Full Disk
//! Access pane. Running a cleanup lives in `clean`.

use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use super::model::{Disk, Progress, Recommendation, ScanInfo, Tier, TreeNode};
use super::recommend::{self, Built};
use super::run::{self, StorageState};
use super::store::{self, Cached};
use super::{chrome_clones, fsmeta, privacy, rules, script, worktrees};
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StorageView {
    pub home: String,
    pub disk: Option<Disk>,
    pub scan: Option<ScanInfo>,
    pub tree: Option<TreeNode>,
    pub recommendations: Vec<Recommendation>,
    pub scanning: bool,
    pub progress: Option<Progress>,
    /// A cleanup run is in progress.
    pub cleaning: bool,
    /// The owner opted in to scanning private folders.
    pub include_private: bool,
    /// Names for the grey "Private folders (not scanned)" tile; empty when opted in.
    pub private_folders: Vec<String>,
}

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StorageSummary {
    pub disk: Option<Disk>,
    pub scanned_at: Option<String>,
    pub safe_bytes: u64,
    pub safe_count: usize,
    pub review_bytes: u64,
    pub review_count: usize,
    pub scanning: bool,
}

pub(super) fn home_string() -> AppResult<String> {
    Ok(run::home()?.to_string_lossy().trim_end_matches('/').to_string())
}

/// "2026-10-15 4.30 PM" for the Trash folder name (no colons in file names).
pub(super) fn stamp() -> String {
    chrono::Local::now().format("%Y-%m-%d %-I.%M %p").to_string()
}

/// The cached scan plus today's thread facts and the private-folder choice.
pub(super) struct Loaded {
    pub cached: Option<Cached>,
    pub ctx: rules::Ctx,
    pub include_private: bool,
}

/// Findings in private folders are dropped unless the owner opted in, so an
/// older scan never offers to move something macOS would ask about.
pub(super) async fn load(state: &AppState, home: &str) -> AppResult<Loaded> {
    let now = chrono::Utc::now().timestamp();
    let (row, ctx, include_private) = state
        .db
        .read(move |c| Ok((store::latest_row(c)?, worktrees::ctx(c, now)?, privacy::include_private(c))))
        .await?;
    let cached = match row {
        Some(row) => Some(tokio::task::spawn_blocking(move || row.parse()).await??),
        None => None,
    };
    let cached = match (cached, include_private) {
        (Some(c), false) => {
            let findings = c.findings.iter().filter(|f| !privacy::is_private_path(&f.path, home)).cloned().collect();
            Some(Cached { findings, ..c })
        }
        (c, _) => c,
    };
    Ok(Loaded { cached, ctx, include_private })
}

pub(super) fn recs<'a>(cached: &'a Option<Cached>, ctx: &rules::Ctx, home: &str) -> Vec<Built<'a>> {
    cached.as_ref().map(|c| recommend::build(&c.findings, ctx, home, &stamp())).unwrap_or_default()
}

#[tauri::command]
#[specta::specta]
pub async fn storage_view(state: State<'_, AppState>, st: State<'_, StorageState>) -> AppResult<StorageView> {
    let home = home_string()?;
    let Loaded { cached, ctx, include_private } = load(&state, &home).await?;
    let recommendations = recs(&cached, &ctx, &home).into_iter().map(|b| b.rec).collect();
    let (scan, tree) = match cached {
        Some(c) => (Some(c.info), Some(c.tree)),
        None => (None, None),
    };
    let private_folders =
        if include_private { Vec::new() } else { privacy::LABELS.iter().map(|s| s.to_string()).collect() };
    Ok(StorageView {
        disk: fsmeta::disk(std::path::Path::new(&home)),
        home,
        scan,
        tree,
        recommendations,
        scanning: st.is_running(),
        progress: st.progress(),
        cleaning: st.is_cleaning(),
        include_private,
        private_folders,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn storage_summary(state: State<'_, AppState>, st: State<'_, StorageState>) -> AppResult<StorageSummary> {
    let home = home_string()?;
    let Loaded { cached, ctx, .. } = load(&state, &home).await?;
    let built = recs(&cached, &ctx, &home);
    let sum = |t: Tier| built.iter().filter(|b| b.rec.tier == t).map(|b| b.rec.bytes).sum::<u64>();
    let count = |t: Tier| built.iter().filter(|b| b.rec.tier == t).count();
    Ok(StorageSummary {
        disk: fsmeta::disk(std::path::Path::new(&home)),
        scanned_at: cached.as_ref().map(|c| c.info.finished_at.clone()),
        safe_bytes: sum(Tier::Safe),
        safe_count: count(Tier::Safe),
        review_bytes: sum(Tier::Review),
        review_count: count(Tier::Review),
        scanning: st.is_running(),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn storage_scan(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    run::start(&app, state.db.clone(), false)
}

#[tauri::command]
#[specta::specta]
pub async fn storage_cancel(st: State<'_, StorageState>) -> AppResult<()> {
    st.cancel();
    Ok(())
}

pub(super) fn validate_ids(ids: &[String]) -> AppResult<()> {
    if ids.is_empty() || ids.len() > rules::RULES.len() {
        return Err(AppError::invalid("Select between one and all of the recommendations."));
    }
    if let Some(bad) = ids.iter().find(|id| rules::find(id).is_none()) {
        return Err(AppError::invalid(format!("'{}' is not a recommendation.", bad.chars().take(40).collect::<String>())));
    }
    Ok(())
}

/// A commented bash script for the selected items; Dossier never runs it.
#[tauri::command]
#[specta::specta]
pub async fn storage_script(state: State<'_, AppState>, ids: Vec<String>) -> AppResult<String> {
    validate_ids(&ids)?;
    let home = home_string()?;
    let Loaded { cached, ctx, .. } = load(&state, &home).await?;
    let built = recs(&cached, &ctx, &home);
    let items: Vec<script::ScriptItem> = built
        .iter()
        .filter(|b| ids.contains(&b.rec.id))
        .map(|b| script::ScriptItem { rec: &b.rec, lines: b.lines.clone() })
        .collect();
    if items.is_empty() {
        return Err(AppError::invalid("None of those items are in the current scan. Rescan and try again."));
    }
    let generated = chrono::Local::now().format("%b %-d, %Y at %-I:%M %p").to_string();
    Ok(script::build(&items, &generated, &stamp()))
}

/// Show a path inside the home folder, or one of Chrome's old update
/// copies, in Finder.
#[tauri::command]
#[specta::specta]
pub async fn storage_reveal(app: AppHandle, path: String) -> AppResult<()> {
    let home = home_string()?;
    let ok_shape = path.len() < 4096
        && (path == home || recommend::is_inside(&path, &home) || chrome_clones::is_copy_path(&path))
        && !path.split('/').any(|c| c == ".." || c == ".");
    if !ok_shape {
        return Err(AppError::invalid("Dossier only reveals items inside your home folder."));
    }
    let p = std::path::PathBuf::from(&path);
    if std::fs::symlink_metadata(&p).is_err() {
        return Err(AppError::not_found(path));
    }
    app.opener()
        .reveal_item_in_dir(&p)
        .map_err(|e| AppError::External(format!("could not show {}: {e}", p.display())))
}

/// System Settings → Privacy & Security → Full Disk Access.
pub const FULL_DISK_ACCESS_URL: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";

/// Open the Full Disk Access pane so the owner can allow Dossier once
/// instead of answering a prompt per folder.
#[tauri::command]
#[specta::specta]
pub async fn storage_open_full_disk_access(app: AppHandle) -> AppResult<()> {
    app.opener()
        .open_url(FULL_DISK_ACCESS_URL, None::<&str>)
        .map_err(|e| AppError::External(format!("could not open System Settings: {e}")))
}
