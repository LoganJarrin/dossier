//! One cleanup item: its allowlisted tool command, or each of its paths
//! checked again by `guard` and then moved to the Trash or removed with git.
//! Paths the owner cleans up by hand (Ollama, Chrome's model) are skipped.
//! Chrome's old update copies are deleted for good by `chrome_clones`.

use std::collections::HashSet;
use std::path::Path;

use serde::Serialize;

use super::exec::{self, ToolError};
use super::model::{Action, Finding};
use super::recommend::Built;
use super::rules::{self, Rule};
use super::tools::{self, PathOverride};
use super::{chrome_clones, fsmeta, guard, worktrees};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ItemState {
    Running,
    Done,
    Failed,
    Skipped,
}

/// One line of the run's progress (`storage://clean-progress`) and result.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "storage://clean-progress")]
#[serde(rename_all = "camelCase")]
pub struct ItemReport {
    pub id: String,
    pub title: String,
    pub state: ItemState,
    /// The scan's size of what was handled.
    pub bytes: u64,
    /// Free space gained while this item ran (statfs).
    pub freed: u64,
    /// Bytes moved to the Trash: still on disk until the Trash is emptied.
    pub trashed: u64,
    pub message: Option<String>,
}

/// Facts every item needs beyond itself.
pub struct Env<'a> {
    pub home: &'a str,
    pub live_worktrees: &'a HashSet<String>,
    pub merged_prs: &'a HashSet<String>,
    pub agents_busy: bool,
}

/// What an item did, for the report and the cached scan.
pub struct Outcome {
    pub report: ItemReport,
    /// (path, bytes, files) removed or moved to the Trash.
    pub gone: Vec<(String, u64, u64)>,
    /// Findings to forget without shrinking the tree (a prune keeps some).
    pub forget: Vec<String>,
}

pub fn report(b: &Built, state: ItemState, bytes: u64, trashed: u64, message: Option<String>) -> ItemReport {
    ItemReport { id: b.rec.id.clone(), title: b.rec.title.clone(), state, bytes, freed: 0, trashed, message }
}

fn only(report: ItemReport) -> Outcome {
    Outcome { report, gone: Vec::new(), forget: Vec::new() }
}

fn rel<'a>(path: &'a str, home: &str) -> &'a str {
    path.strip_prefix(home).and_then(|r| r.strip_prefix('/')).unwrap_or("")
}

async fn trash(path: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        #[allow(unused_mut)]
        let mut ctx = trash::TrashContext::new();
        #[cfg(target_os = "macos")]
        {
            use trash::macos::{DeleteMethod, TrashContextExtMacos};
            ctx.set_delete_method(DeleteMethod::NsFileManager);
        }
        ctx.delete(&path).map_err(|e| format!("Could not move {path} to the Trash: {e}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Run one item and measure the free space it gave back.
pub async fn run_item(b: &Built<'_>, env: &Env<'_>) -> Outcome {
    let free = || fsmeta::disk(Path::new(env.home)).map(|d| d.free).unwrap_or(0);
    let before = free();
    let mut out = match (rules::find(&b.rec.id), b.rec.action) {
        (None, _) | (_, Action::Manual) => {
            only(report(b, ItemState::Skipped, 0, 0, Some("Manual: the script has the steps.".into())))
        }
        (Some(rule), Action::Command) => run_command(b, rule, env).await,
        (Some(rule), Action::Delete) => run_delete(b, rule).await,
        (Some(rule), _) => run_paths(b, rule, env).await,
    };
    out.report.freed = free().saturating_sub(before);
    out
}

async fn run_command(b: &Built<'_>, rule: &Rule, env: &Env<'_>) -> Outcome {
    let Some(tool) = tools::for_rule(rule.id) else {
        return only(report(b, ItemState::Failed, 0, 0, Some("This item has no command Dossier may run.".into())));
    };
    match exec::run(tool, Path::new(env.home)).await {
        Ok(()) => {
            let paths: Vec<(String, u64, u64)> = b.findings.iter().map(|f| (f.path.clone(), f.bytes, f.files)).collect();
            let report = report(b, ItemState::Done, b.rec.bytes, 0, None);
            if rule.partial {
                Outcome { report, gone: Vec::new(), forget: paths.into_iter().map(|p| p.0).collect() }
            } else {
                Outcome { report, gone: paths, forget: Vec::new() }
            }
        }
        Err(ToolError::NotInstalled(m)) => only(report(b, ItemState::Skipped, 0, 0, Some(m))),
        Err(ToolError::Failed(m)) => only(report(b, ItemState::Failed, 0, 0, Some(m))),
    }
}

/// `Ok(true)` when the path went to the Trash, `Ok(false)` when it was removed.
async fn clean_path(f: &Finding, rule: &Rule, env: &Env<'_>) -> Result<bool, String> {
    guard::check(&f.path, env.home, rule)?;
    guard::check_disk(&f.path, rule)?;
    if rule.action() == Action::Worktree {
        let live = env.live_worktrees.contains(&f.path);
        return worktrees::remove(&f.path, live, env.merged_prs).await.map(|_| false).map_err(|e| e.to_string());
    }
    if let Some(PathOverride::Tool(t)) = tools::for_rel(rel(&f.path, env.home)) {
        match exec::run(t, Path::new(env.home)).await {
            Ok(()) => return Ok(false),
            // Not installed: the folder is still only a cache, so move it.
            Err(ToolError::NotInstalled(_)) => {}
            Err(ToolError::Failed(m)) => return Err(m),
        }
    }
    trash(f.path.clone()).await.map(|_| true)
}

/// Chrome's old update copies: listed again from disk and deleted, keeping
/// the newest, whatever the scan saw. Each path is checked by `chrome_clones`.
async fn run_delete(b: &Built<'_>, rule: &Rule) -> Outcome {
    if rule.kind != chrome_clones::KIND {
        return only(report(b, ItemState::Failed, 0, 0, Some("Dossier only deletes Chrome's old update copies.".into())));
    }
    let Some(base) = chrome_clones::base() else {
        let forget = b.findings.iter().map(|f| f.path.clone()).collect();
        let r = report(b, ItemState::Skipped, 0, 0, Some("Chrome's update-copies folder is gone.".into()));
        return Outcome { report: r, gone: Vec::new(), forget };
    };
    let done = match tokio::task::spawn_blocking(move || chrome_clones::delete_old(&base)).await {
        Ok(d) => d,
        Err(e) => return only(report(b, ItemState::Failed, 0, 0, Some(e.to_string()))),
    };
    let state = match (done.removed.is_empty(), done.errors.is_empty()) {
        (false, _) => ItemState::Done,
        (true, false) => ItemState::Failed,
        (true, true) => ItemState::Skipped,
    };
    let message = summary(&done.errors, 0, done.removed.len() + done.errors.len());
    // The copies sit outside home, so they were never in the size tree.
    let forget = b.findings.iter().map(|f| f.path.clone()).collect();
    Outcome { report: report(b, state, done.bytes(), 0, message), gone: Vec::new(), forget }
}

/// The sentence under an item that did not fully succeed (pure).
pub fn summary(errors: &[String], manual: usize, total: usize) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(first) = errors.first() {
        parts.push(if total == 1 { first.clone() } else { format!("{} of {total} not cleaned: {first}", errors.len()) });
    }
    if manual > 0 {
        parts.push(format!("{manual} left to clean up by hand (see the script)."));
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

async fn run_paths(b: &Built<'_>, rule: &Rule, env: &Env<'_>) -> Outcome {
    if rule.id == "dossier_agent_cache" && env.agents_busy {
        let m = "Agents are running, so their caches are in use. Try again once every run has finished.";
        return only(report(b, ItemState::Failed, 0, 0, Some(m.into())));
    }
    let (mut gone, mut errors, mut trashed, mut manual) = (Vec::new(), Vec::new(), 0u64, 0usize);
    for f in &b.findings {
        if tools::is_manual(&f.path, env.home) {
            manual += 1;
            continue;
        }
        match clean_path(f, rule, env).await {
            Ok(to_trash) => {
                trashed += if to_trash { f.bytes } else { 0 };
                gone.push((f.path.clone(), f.bytes, f.files));
            }
            Err(e) => errors.push(e),
        }
    }
    let state = match (gone.is_empty(), errors.is_empty()) {
        (false, _) => ItemState::Done,
        (true, false) => ItemState::Failed,
        (true, true) => ItemState::Skipped,
    };
    let bytes: u64 = gone.iter().map(|g| g.1).sum();
    let message = summary(&errors, manual, b.findings.len());
    log::info!("storage: cleaned {} path(s) for {}", gone.len(), rule.id);
    Outcome { report: report(b, state, bytes, trashed, message), gone, forget: Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summaries() {
        assert_eq!(summary(&[], 0, 3), None);
        assert_eq!(summary(&["x is a link.".into()], 0, 1).as_deref(), Some("x is a link."));
        assert_eq!(
            summary(&["a failed.".into(), "b failed.".into()], 1, 4).as_deref(),
            Some("2 of 4 not cleaned: a failed. 1 left to clean up by hand (see the script).")
        );
    }
}
