//! Tauri commands for the notes module. Thin wrappers: validation lives in
//! `validate`, logic in `pages` / `search` / `targets` / `comments`.

use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use super::comments::{self, Anchor, Comment, InboxItem, NewComment};
use super::pages::{self, NewPage, Page, PageMeta, PagePatch, RestoreMode};
use super::search::{self, PageRef, SearchHit};
use super::{targets, validate};
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

// ---- pages ---------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn notes_tree(state: State<'_, AppState>) -> AppResult<Vec<PageMeta>> {
    state.db.call(|c| pages::list_tree(c)).await
}

#[tauri::command]
#[specta::specta]
pub async fn notes_trash_list(state: State<'_, AppState>) -> AppResult<Vec<PageMeta>> {
    state.db.call(|c| pages::list_trash(c)).await
}

#[tauri::command]
#[specta::specta]
pub async fn notes_get(state: State<'_, AppState>, id: String) -> AppResult<Page> {
    validate::uuid(&id, "page")?;
    state.db.call(move |c| pages::get(c, &id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn notes_create(
    state: State<'_, AppState>,
    parent_id: Option<String>,
    title: Option<String>,
    icon: Option<String>,
) -> AppResult<Page> {
    if let Some(p) = &parent_id {
        validate::uuid(p, "parent page")?;
    }
    let new = NewPage { parent_id, title: title.unwrap_or_default(), icon, ..Default::default() };
    state.db.call(move |c| pages::create(c, new)).await
}

#[tauri::command]
#[specta::specta]
pub async fn notes_update(state: State<'_, AppState>, id: String, patch: PagePatch) -> AppResult<PageMeta> {
    validate::uuid(&id, "page")?;
    let checked = tokio::task::spawn_blocking(move || pages::check(patch)).await??;
    state.db.call(move |c| pages::apply(c, &id, checked)).await
}

#[tauri::command]
#[specta::specta]
pub async fn notes_move(
    state: State<'_, AppState>,
    id: String,
    parent_id: Option<String>,
    position: Option<f64>,
) -> AppResult<PageMeta> {
    validate::uuid(&id, "page")?;
    if let Some(p) = &parent_id {
        validate::uuid(p, "parent page")?;
    }
    state.db.call(move |c| pages::move_page(c, &id, parent_id.as_deref(), position)).await
}

#[tauri::command]
#[specta::specta]
pub async fn notes_delete(state: State<'_, AppState>, id: String) -> AppResult<()> {
    validate::uuid(&id, "page")?;
    state.db.call(move |c| pages::trash(c, &id)).await
}

/// `mode`: "batch" (default) brings back the pages trashed with it; "alone"
/// brings back just this page, at the root if its parent is gone.
#[tauri::command]
#[specta::specta]
pub async fn notes_restore(state: State<'_, AppState>, id: String, mode: Option<String>) -> AppResult<PageMeta> {
    validate::uuid(&id, "page")?;
    let alone = match mode.as_deref() {
        None | Some("batch") => false,
        Some("alone") => true,
        Some(_) => return Err(AppError::invalid("Restore mode must be batch or alone")),
    };
    state
        .db
        .call(move |c| {
            let mode = if alone { RestoreMode::Alone { fallback_parent: None } } else { RestoreMode::WithBatch };
            pages::restore(c, &id, mode)
        })
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn notes_purge(state: State<'_, AppState>, id: String) -> AppResult<()> {
    validate::uuid(&id, "page")?;
    state.db.call(move |c| pages::purge(c, &id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn notes_empty_trash(state: State<'_, AppState>) -> AppResult<usize> {
    state.db.call(|c| pages::empty_trash(c)).await
}

#[tauri::command]
#[specta::specta]
pub async fn notes_search(state: State<'_, AppState>, query: String, limit: Option<u32>) -> AppResult<Vec<SearchHit>> {
    state.db.call(move |c| search::search(c, &query, limit.unwrap_or(30))).await
}

#[tauri::command]
#[specta::specta]
pub async fn notes_backlinks(state: State<'_, AppState>, id: String) -> AppResult<Vec<PageRef>> {
    validate::uuid(&id, "page")?;
    state.db.call(move |c| search::backlinks(c, &id)).await
}

/// Open or create today's page. `day` is the frontend's local YYYY-MM-DD.
#[tauri::command]
#[specta::specta]
pub async fn notes_daily(state: State<'_, AppState>, day: String) -> AppResult<Page> {
    state.db.call(move |c| targets::daily(c, &day)).await
}

/// Ask where to save, then write the Markdown the frontend produced. The
/// dialog runs in Rust so the webview never gets general filesystem access.
#[tauri::command]
#[specta::specta]
pub async fn notes_export_markdown(app: AppHandle, file_name: String, markdown: String) -> AppResult<Option<String>> {
    if markdown.len() > validate::MAX_CONTENT_BYTES {
        return Err(AppError::invalid("This page is too large to export."));
    }
    let name = sanitize_file_name(&file_name);
    let picked = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter("Markdown", &["md"])
            .set_file_name(name)
            .blocking_save_file()
    })
    .await?;
    let Some(picked) = picked else { return Ok(None) };
    let path = picked
        .into_path()
        .map_err(|e| AppError::Internal(format!("could not resolve the chosen path: {e}")))?;
    tokio::fs::write(&path, markdown).await?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

fn sanitize_file_name(name: &str) -> String {
    let base: String = name
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() { '-' } else { c })
        .take(120)
        .collect();
    let base = base.trim().trim_matches('.');
    let base = if base.is_empty() { "Untitled" } else { base };
    if base.to_lowercase().ends_with(".md") {
        base.to_string()
    } else {
        format!("{base}.md")
    }
}

// ---- comments ------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn notes_comments_list(
    state: State<'_, AppState>,
    target_kind: String,
    target_id: String,
) -> AppResult<Vec<Comment>> {
    state.db.call(move |c| comments::list(c, &target_kind, &target_id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn notes_comment_add(
    state: State<'_, AppState>,
    target_kind: String,
    target_id: String,
    anchor: Option<Anchor>,
    body: String,
    parent_id: Option<String>,
) -> AppResult<Comment> {
    if let Some(p) = &parent_id {
        validate::uuid(p, "parent comment")?;
    }
    let new = NewComment { target_kind, target_id, anchor, body, parent_id };
    state.db.call(move |c| comments::add(c, new)).await
}

#[tauri::command]
#[specta::specta]
pub async fn notes_comment_update(
    state: State<'_, AppState>,
    id: String,
    body: Option<String>,
    resolved: Option<bool>,
) -> AppResult<Comment> {
    validate::uuid(&id, "comment")?;
    state.db.call(move |c| comments::update(c, &id, body, resolved)).await
}

#[tauri::command]
#[specta::specta]
pub async fn notes_comment_delete(state: State<'_, AppState>, id: String) -> AppResult<()> {
    validate::uuid(&id, "comment")?;
    state.db.call(move |c| comments::delete(c, &id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn notes_comments_inbox(state: State<'_, AppState>) -> AppResult<Vec<InboxItem>> {
    state.db.call(|c| comments::inbox(c, 200)).await
}

#[cfg(test)]
mod tests {
    use super::sanitize_file_name;

    #[test]
    fn file_names_are_sanitized() {
        assert_eq!(sanitize_file_name("a/b:c"), "a-b-c.md");
        assert_eq!(sanitize_file_name("  "), "Untitled.md");
        assert_eq!(sanitize_file_name("notes.md"), "notes.md");
    }
}
