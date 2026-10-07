//! Import from progress (backup file or Neon) and export (JSON, CSV).

use std::path::PathBuf;

use serde::Serialize;
use tauri::State;

use super::day;
use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;
use crate::core::AppState;
use crate::modules::workouts::export;
use crate::modules::workouts::import::apply::{ImportReport, Mode};
use crate::modules::workouts::import::{import_value, neon};
use crate::modules::workouts::repo::{cache::load_cached, logs::load_saved_foods};

const MAX_IMPORT_BYTES: u64 = 64 * 1024 * 1024;

fn file_path(p: &str) -> AppResult<PathBuf> {
    let path = PathBuf::from(p.trim());
    if p.trim().is_empty() || !path.is_absolute() {
        return Err(AppError::invalid("Choose a file with the picker"));
    }
    Ok(path)
}

fn mode(m: &str) -> AppResult<Mode> {
    Mode::parse(m).ok_or_else(|| AppError::invalid("Import mode must be replace or merge"))
}

/// Import progress's "export backup (.json)" file.
#[tauri::command]
#[specta::specta]
pub async fn workouts_import_progress_json(
    state: State<'_, AppState>,
    path: String,
    mode: String,
) -> AppResult<ImportReport> {
    let path = file_path(&path)?;
    let mode = self::mode(&mode)?;
    let meta = tokio::fs::metadata(&path).await?;
    if meta.len() > MAX_IMPORT_BYTES {
        return Err(AppError::invalid("That file is larger than 64 MB — is it a training backup?"));
    }
    let raw = tokio::fs::read_to_string(&path).await?;
    let value: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|_| AppError::invalid("That file isn't valid JSON"))?;
    state.db.call(move |c| import_value(c, &value, mode, "json")).await
}

/// Import straight from progress's Neon database (read-only, URL never stored).
#[tauri::command]
#[specta::specta]
pub async fn workouts_import_progress_neon(
    state: State<'_, AppState>,
    database_url: String,
    space: String,
    mode: String,
) -> AppResult<ImportReport> {
    let mode = self::mode(&mode)?;
    if database_url.len() > 2048 {
        return Err(AppError::invalid("That connection string is too long"));
    }
    let value = neon::fetch_app_state(&database_url, space.trim()).await?;
    drop(database_url);
    state.db.call(move |c| import_value(c, &value, mode, "neon")).await
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportLogRow {
    pub id: i64,
    pub source: String,
    pub mode: String,
    pub counts: serde_json::Value,
    pub warnings: usize,
    pub imported_at: String,
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_import_history(state: State<'_, AppState>) -> AppResult<Vec<ImportLogRow>> {
    state
        .db
        .call(|c| {
            let mut st = c.prepare(
                "SELECT id, source, mode, counts, warnings, imported_at FROM workouts_import_log ORDER BY id DESC LIMIT 20",
            )?;
            let rows = st
                .query_map([], |r| {
                    let counts: String = r.get(3)?;
                    let warnings: String = r.get(4)?;
                    Ok(ImportLogRow {
                        id: r.get(0)?,
                        source: r.get(1)?,
                        mode: r.get(2)?,
                        counts: serde_json::from_str(&counts).unwrap_or_default(),
                        warnings: serde_json::from_str::<Vec<String>>(&warnings).map(|w| w.len()).unwrap_or(0),
                        imported_at: r.get(5)?,
                    })
                })?
                .collect::<Result<_, _>>()?;
            Ok(rows)
        })
        .await
}

/// Write a progress-compatible AppData backup to `path`.
#[tauri::command]
#[specta::specta]
pub async fn workouts_export_json(state: State<'_, AppState>, path: String, today: String) -> AppResult<()> {
    let path = file_path(&path)?;
    day(&today)?;
    let (data, saved) = state.db.call(|c| Ok((load_cached(c)?, load_saved_foods(c)?))).await?;
    let body = serde_json::to_string_pretty(&export::to_app_data(&data, &saved, &today, &now_rfc3339()))?;
    tokio::fs::write(&path, body).await?;
    Ok(())
}

/// kind: "sets" | "bodyweight"
#[tauri::command]
#[specta::specta]
pub async fn workouts_export_csv(state: State<'_, AppState>, kind: String, path: String) -> AppResult<()> {
    let path = file_path(&path)?;
    if kind != "sets" && kind != "bodyweight" {
        return Err(AppError::invalid("CSV export is sets or bodyweight"));
    }
    let data = state.db.call(|c| load_cached(c)).await?;
    let body = if kind == "sets" { export::sets_csv(&data) } else { export::bodyweight_csv(&data) };
    tokio::fs::write(&path, body).await?;
    Ok(())
}
