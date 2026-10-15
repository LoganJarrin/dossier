//! "Clean up selected": the chosen items run one after another, never during
//! a scan and never two runs at once. Each item reports `running`, then
//! `done` / `failed` / `skipped` on `storage://clean-progress`; the result
//! carries free space before and after (statfs) and what went to the Trash.
//! Afterwards the cached scan forgets what was removed.

use std::path::Path;

use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_specta::Event as _;

use super::clean_item::{self, Env, ItemReport, ItemState};
use super::commands::{home_string, load, recs, validate_ids, Loaded};
use super::model::{Finding, Tier};
use super::recommend::{is_inside, Built};
use super::run::StorageState;
use super::{fsmeta, store, tree, worktrees};
use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CleanRun {
    pub items: Vec<ItemReport>,
    pub free_before: u64,
    pub free_after: u64,
    /// Free space gained over the whole run.
    pub freed: u64,
    /// Moved to the Trash: reclaimed once the Trash is emptied.
    pub trashed: u64,
}

/// The items to run, in the panel's order, plus ids no longer in the scan
/// (pure). Review items run only when the owner ticked them on purpose.
pub fn plan<'b, 'a>(built: &'b [Built<'a>], ids: &[String], include_review: bool) -> AppResult<(Vec<&'b Built<'a>>, Vec<String>)> {
    let chosen: Vec<&Built> = built.iter().filter(|b| ids.contains(&b.rec.id)).collect();
    if !include_review && chosen.iter().any(|b| b.rec.tier == Tier::Review) {
        return Err(AppError::invalid("Review items run only after you tick them and confirm."));
    }
    if chosen.is_empty() {
        return Err(AppError::invalid("None of those items are in the current scan. Rescan and try again."));
    }
    let missing = ids.iter().filter(|id| !built.iter().any(|b| &b.rec.id == *id)).cloned().collect();
    Ok((chosen, missing))
}

/// Whether a finding at `path` is gone after the run (pure).
pub fn removed(path: &str, gone: &[(String, u64, u64)], forget: &[String]) -> bool {
    gone.iter().any(|(g, _, _)| path == g || is_inside(path, g)) || forget.iter().any(|g| path == g)
}

async fn agents_active(state: &AppState) -> AppResult<bool> {
    state.db.call(|c| crate::modules::agents::queries::any_active(c)).await
}

/// Update the newest cached scan (read fresh, so findings hidden from the
/// view, such as private folders, are kept).
pub(super) async fn update_cache(db: &Db, gone: Vec<(String, u64, u64)>, forget: Vec<String>) -> AppResult<()> {
    if gone.is_empty() && forget.is_empty() {
        return Ok(());
    }
    let Some(row) = db.read(|c| store::latest_row(c)).await? else { return Ok(()) };
    // Parse and re-encode off the lock. A scan saved meanwhile is a newer row
    // that already reflects the cleanup; this one is updated by id regardless.
    let (id, patch) = tokio::task::spawn_blocking(move || -> AppResult<(i64, store::Patch)> {
        let cached = row.parse()?;
        let new_tree = gone.iter().fold(cached.tree.clone(), |t, (p, b, n)| tree::without(&t, p, *b, *n));
        let findings: Vec<Finding> =
            cached.findings.into_iter().filter(|f| !removed(&f.path, &gone, &forget)).collect();
        Ok((cached.id, store::Patch::new(&new_tree, &findings)?))
    })
    .await??;
    db.call(move |c| store::update(c, id, &patch)).await
}

fn missing_report(id: String) -> ItemReport {
    ItemReport {
        title: id.clone(),
        id,
        state: ItemState::Skipped,
        bytes: 0,
        freed: 0,
        trashed: 0,
        message: Some("No longer in the scan.".into()),
    }
}

/// Run every chosen item in turn after the owner confirmed the list.
#[tauri::command]
#[specta::specta]
pub async fn storage_clean_many(
    app: AppHandle,
    state: State<'_, AppState>,
    st: State<'_, StorageState>,
    ids: Vec<String>,
    include_review: bool,
) -> AppResult<CleanRun> {
    validate_ids(&ids)?;
    let _running = st.begin_clean()?;
    let home = home_string()?;
    let Loaded { cached, ctx, .. } = load(&state, &home).await?;
    let built = recs(&cached, &ctx, &home);
    let (chosen, missing) = plan(&built, &ids, include_review)?;
    let merged_prs = state.db.call(|c| worktrees::merged_pr_paths(c)).await?;
    let agents_busy = agents_active(&state).await?;
    let env = Env { home: &home, live_worktrees: &ctx.live_worktrees, merged_prs: &merged_prs, agents_busy };
    let free = || fsmeta::disk(Path::new(&home)).map(|d| d.free).unwrap_or(0);
    let free_before = free();
    let (mut items, mut gone, mut forget) = (Vec::new(), Vec::new(), Vec::new());
    for b in chosen {
        let _ = clean_item::report(b, ItemState::Running, 0, 0, None).emit(&app);
        let out = clean_item::run_item(b, &env).await;
        let _ = out.report.emit(&app);
        items.push(out.report);
        gone.extend(out.gone);
        forget.extend(out.forget);
    }
    for id in missing {
        let r = missing_report(id);
        let _ = r.emit(&app);
        items.push(r);
    }
    update_cache(&state.db, gone, forget).await?;
    let free_after = free();
    let trashed: u64 = items.iter().map(|i| i.trashed).sum();
    log::info!("storage: cleanup run of {} item(s) freed {} bytes", items.len(), free_after.saturating_sub(free_before));
    Ok(CleanRun { items, free_before, free_after, freed: free_after.saturating_sub(free_before), trashed })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::storage::recommend::build;
    use crate::modules::storage::rules::Ctx;

    const GB: u64 = 1_000_000_000;

    fn f(kind: &str, path: &str) -> Finding {
        Finding { kind: kind.into(), path: path.into(), bytes: 2 * GB, files: 3, newest: Some(0), project_newest: None, worktree: None }
    }

    fn findings() -> Vec<Finding> {
        vec![f("npm_cache", "/Users/o/.npm/_cacache"), f("ai_models", "/Users/o/.cache/huggingface/hub")]
    }

    #[test]
    fn review_items_need_the_owner_s_tick() {
        let fs = findings();
        let built = build(&fs, &Ctx::default(), "/Users/o", "s");
        let ids = vec!["npm_cache".to_string(), "ai_models".to_string()];
        assert!(plan(&built, &ids, false).is_err());
        let (chosen, missing) = plan(&built, &ids, true).unwrap();
        assert_eq!(chosen.len(), 2);
        assert_eq!(chosen[0].rec.id, "npm_cache", "Safe first, as the panel shows them");
        assert!(missing.is_empty());
        let (only_safe, _) = plan(&built, &ids[..1], false).unwrap();
        assert_eq!(only_safe.len(), 1);
    }

    #[test]
    fn ids_not_in_the_scan_are_reported() {
        let fs = findings();
        let built = build(&fs, &Ctx::default(), "/Users/o", "s");
        let (_, missing) = plan(&built, &["npm_cache".to_string(), "homebrew_cache".to_string()], false).unwrap();
        assert_eq!(missing, vec!["homebrew_cache".to_string()]);
        assert!(plan(&built, &["homebrew_cache".to_string()], false).is_err(), "nothing to run");
    }

    #[test]
    fn removed_covers_children_and_forgotten_paths() {
        let gone = vec![("/h/a".to_string(), 1, 1)];
        let forget = vec!["/h/pnpm".to_string()];
        assert!(removed("/h/a", &gone, &forget));
        assert!(removed("/h/a/b", &gone, &forget));
        assert!(!removed("/h/ab", &gone, &forget));
        assert!(removed("/h/pnpm", &gone, &forget));
        assert!(!removed("/h/pnpm/x", &gone, &forget), "only the finding itself");
    }
}
