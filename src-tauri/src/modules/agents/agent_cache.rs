//! Settings → Agents: the agent cache's size and "Clear agent caches".
//! The cache root is `agent_env::cache_root`; clearing removes its contents
//! (never the root itself, never following symlinks) and is refused while any
//! run is starting, working or waiting for the owner.

use std::path::Path;

use serde::Serialize;
use tauri::State;

use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

use super::agent_env;
use super::AgentsState;

#[derive(Debug, Clone, Serialize, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CacheInfo {
    pub path: String,
    pub bytes: u64,
    pub exists: bool,
}

/// Total size of regular files under `dir`; symlinks are counted as links,
/// never followed. Unreadable entries are skipped. Blocking I/O.
pub fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .flatten()
        .map(|e| match e.path().symlink_metadata() {
            Ok(m) if m.is_dir() => dir_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

/// Remove everything inside `root`, keeping `root`. Returns how many entries
/// were removed; the first failure is reported. Blocking I/O.
pub fn clear_contents(root: &Path) -> Result<usize, String> {
    let entries = match std::fs::read_dir(root) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(format!("could not read {}: {e}", root.display())),
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let is_dir = path.symlink_metadata().map(|m| m.is_dir()).unwrap_or(false);
        let result = if is_dir { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
        result.map_err(|e| format!("could not remove {}: {e}", path.display()))?;
        removed += 1;
    }
    Ok(removed)
}

fn root() -> AppResult<std::path::PathBuf> {
    dirs::home_dir().map(|h| agent_env::cache_root(&h)).ok_or_else(|| AppError::Internal("no home directory".into()))
}

async fn info_for(root: std::path::PathBuf) -> AppResult<CacheInfo> {
    tokio::task::spawn_blocking(move || CacheInfo {
        path: root.to_string_lossy().to_string(),
        bytes: dir_size(&root),
        exists: root.is_dir(),
    })
    .await
    .map_err(|e| AppError::Internal(format!("measuring the agent cache failed: {e}")))
}

#[tauri::command]
#[specta::specta]
pub async fn agents_cache_info() -> AppResult<CacheInfo> {
    info_for(root()?).await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_cache_clear(state: State<'_, AppState>, agents: State<'_, AgentsState>) -> AppResult<CacheInfo> {
    let active = state.db.read(|c| Ok(super::queries::run_counts(c)?.live())).await?;
    if agents.supervisor.live_count() > 0 || active > 0 {
        return Err(AppError::Conflict("Agents are running, so their caches are in use. Clear them once every run has finished.".into()));
    }
    let dir = root()?;
    let target = dir.clone();
    tokio::task::spawn_blocking(move || clear_contents(&target))
        .await
        .map_err(|e| AppError::Internal(format!("clearing the agent cache failed: {e}")))?
        .map_err(AppError::External)?;
    info_for(dir).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_and_clear_keep_the_root_and_skip_symlink_targets() {
        let base = std::env::temp_dir().join(format!("dossier-agent-cache-{}", std::process::id()));
        let root = base.join("cache");
        let outside = base.join("outside");
        std::fs::create_dir_all(root.join("npm/a")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(root.join("npm/a/f"), vec![0u8; 100]).unwrap();
        std::fs::write(root.join("top"), vec![0u8; 20]).unwrap();
        std::fs::write(outside.join("keep"), vec![0u8; 5000]).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
        let size = dir_size(&root);
        assert!((120..1000).contains(&size), "symlinked folders are not followed: {size}");
        assert!(clear_contents(&root).unwrap() >= 2);
        assert!(root.is_dir(), "the root itself stays");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        assert!(outside.join("keep").is_file(), "a symlink's target survives clearing");
        assert_eq!(clear_contents(&base.join("missing")).unwrap(), 0);
        assert_eq!(dir_size(&base.join("missing")), 0);
        let _ = std::fs::remove_dir_all(&base);
    }
}
