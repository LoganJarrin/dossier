//! `agents_files_*`: the Files tab. Both take a thread id; the file path is
//! relative to that thread's worktree and must stay inside it.

use tauri::State;

use super::list::{self, FileTree};
use super::read::{self, FileView};
use crate::core::error::AppResult;
use crate::core::AppState;

#[tauri::command]
#[specta::specta]
pub async fn agents_files_list(state: State<'_, AppState>, thread_id: String) -> AppResult<FileTree> {
    let root = super::worktree_root(&state.db, &thread_id).await?;
    list::list(&root).await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_files_read(state: State<'_, AppState>, thread_id: String, path: String) -> AppResult<FileView> {
    let root = super::worktree_root(&state.db, &thread_id).await?;
    tokio::task::spawn_blocking(move || read::read(&root, &path)).await?
}
