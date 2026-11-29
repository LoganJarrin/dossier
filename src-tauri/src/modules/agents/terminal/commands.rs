//! `agents_term_*`: the thread page's terminal panel. Every terminal is the
//! owner's own shell (unsandboxed), started from a thread id; the webview
//! never names a path or a program.

use tauri::{AppHandle, State};

use super::{TermInfo, TermOpened};
use crate::core::error::AppResult;
use crate::core::AppState;

/// Bytes of keyboard or paste input per call; the panel splits larger pastes.
pub const MAX_INPUT: usize = 64 * 1024;

/// Start the owner's login shell (`$SHELL -l`) in the thread's worktree.
#[tauri::command]
#[specta::specta]
pub async fn agents_term_open(app: AppHandle, state: State<'_, AppState>, thread_id: String, cols: u16, rows: u16) -> AppResult<TermOpened> {
    super::open(&app, &state.db, &thread_id, cols, rows).await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_term_write(id: u32, data: String) -> AppResult<()> {
    super::write(id, data).await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_term_resize(id: u32, cols: u16, rows: u16) -> AppResult<()> {
    super::resize(id, cols, rows).await
}

/// Close the tab: the shell and everything it started in the foreground is hung up.
#[tauri::command]
#[specta::specta]
pub async fn agents_term_close(id: u32) -> AppResult<()> {
    super::close(id);
    Ok(())
}

/// The thread's terminals that still exist in the backend.
#[tauri::command]
#[specta::specta]
pub async fn agents_term_list(thread_id: String) -> AppResult<Vec<TermInfo>> {
    Ok(super::list(&thread_id))
}
