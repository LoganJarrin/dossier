//! Imports (school calendar, Convex export, v1 blob, Dossier JSON), export, and
//! the Settings block: timezone info, the settings patch and the school calendar.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::State;

use super::calendar::CalEvent;
use super::dataset_write::{self, ImportReport};
use super::store::{self, ImportStatus};
use super::{dataset, guards, ics, import_sources, school_source, settings};
use crate::core::day;
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

const MAX_JSON_BYTES: u64 = 64 * 1024 * 1024;

fn existing_file(path: &str) -> AppResult<PathBuf> {
    let p = PathBuf::from(path);
    if !p.is_absolute() {
        return Err(AppError::invalid("choose the file with the picker so Dossier gets its full path"));
    }
    let meta = std::fs::metadata(&p).map_err(|_| AppError::invalid(format!("cannot read {path}")))?;
    if !meta.is_file() {
        return Err(AppError::invalid(format!("{path} is not a file")));
    }
    if meta.len() > MAX_JSON_BYTES {
        return Err(AppError::invalid("that file is larger than 64 MB"));
    }
    Ok(p)
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

#[derive(Deserialize)]
struct CalendarJson {
    #[serde(default)]
    imported: String,
    events: Vec<CalEvent>,
}

/// Replace the school calendar from Google's `.ics`/`.zip` export, or from the
/// earlier tracker's `calendar.json` (times already local).
#[tauri::command]
#[specta::specta]
pub async fn study_import_calendar(state: State<'_, AppState>, path: String, today: String) -> AppResult<ImportStatus> {
    let today_d = guards::day(&today, "today")?;
    let p = existing_file(&path)?;
    let name = file_name(&p);
    let tz = state.db.call(|c| Ok(settings::effective_timezone(c))).await?;
    // Reading and parsing a large export happens off the database lock.
    let (source, imported_on, zone, events) = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let (source, imported_on, zone, raw) = if ext(&p) == "json" {
            let parsed: CalendarJson = serde_json::from_slice(&std::fs::read(&p)?)
                .map_err(|e| AppError::invalid(format!("that is not a calendar.json export: {e}")))?;
            let on = day::parse(&parsed.imported).map(day::fmt).unwrap_or_else(|| day::fmt(today_d));
            ("calendar-json", on, "as exported".to_string(), parsed.events)
        } else {
            let text = ics::read_calendar_text(&p)?;
            ("ics", day::fmt(today_d), tz.name().to_string(), ics::parse_ics(&text, tz))
        };
        let events: Vec<CalEvent> = raw.iter().filter_map(store::clean_event).collect();
        if events.is_empty() {
            return Err(AppError::invalid("no events found in that file, so the current calendar was kept"));
        }
        Ok((source, imported_on, zone, events))
    })
    .await??;
    state
        .db
        .call(move |c| {
            store::store_batch(c, source, &name, &imported_on, &zone, &events)?;
            store::import_status(c, today_d)?.ok_or_else(|| AppError::Internal("import vanished".into()))
        })
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn study_calendar_status(state: State<'_, AppState>, today: String) -> AppResult<Option<ImportStatus>> {
    let d = guards::day(&today, "today")?;
    state.db.call(move |c| school_source::status(c, d)).await
}

/// Choose (or clear, with `account` = null) the synced Google calendar (or
/// iCal subscription, account `ics`) that holds the school timetable. The
/// frontend kicks a calendar sync afterwards.
#[tauri::command]
#[specta::specta]
pub async fn study_set_school_calendar(
    state: State<'_, AppState>,
    account: Option<String>,
    calendar_id: Option<String>,
) -> AppResult<()> {
    let choice = match (account, calendar_id) {
        (Some(a), Some(id)) => {
            let (a, id) = (a.trim().to_string(), id.trim().to_string());
            let is_ics = a == crate::modules::integrations::ics::ACCOUNT;
            if !is_ics && !crate::core::validate::is_email(&a) {
                return Err(AppError::invalid("that is not a connected Google account"));
            }
            if id.is_empty() || id.len() > 512 {
                return Err(AppError::invalid("the calendar id is missing or too long"));
            }
            Some((a, id))
        }
        (None, None) => None,
        _ => return Err(AppError::invalid("pass both the account and the calendar, or neither")),
    };
    state
        .db
        .call(move |c| {
            let value = match &choice {
                Some((a, id)) => {
                    if crate::modules::integrations::calendars::store::calendar_sync(c, a, id)?.is_none() {
                        return Err(AppError::invalid("that calendar is not connected; reconnect the account in Settings"));
                    }
                    serde_json::json!({ "account": a, "calendarId": id })
                }
                None => serde_json::Value::Null,
            };
            crate::core::settings::put(c, settings::KEY_SCHOOL_CALENDAR, &value)
        })
        .await?;
    // School days decide which blocks exist, so the Google copy follows.
    super::gcal_sync::request(&state.db);
    Ok(())
}

/// Replace all study data from another store. `format` is `convex` (the ZIP
/// from `npx convex export`), `v1` (the localStorage blob) or `dossier`.
#[tauri::command]
#[specta::specta]
pub async fn study_import(state: State<'_, AppState>, path: String, format: String, today: String) -> AppResult<ImportReport> {
    let today = day::fmt(guards::day(&today, "today")?);
    let format = guards::one_of(&format, &["convex", "v1", "dossier"], "format")?;
    let p = existing_file(&path)?;
    let ds = tokio::task::spawn_blocking(move || -> AppResult<dataset::Dataset> {
        match format.as_str() {
            "convex" => Ok(import_sources::from_convex(&import_sources::read_convex_zip(&p)?)),
            "v1" => {
                let text = String::from_utf8_lossy(&std::fs::read(&p)?).into_owned();
                Ok(import_sources::from_v1(&import_sources::parse_v1(&text)?))
            }
            _ => {
                let ds: dataset::Dataset = serde_json::from_slice(&std::fs::read(&p)?)
                    .map_err(|e| AppError::invalid(format!("that is not a Dossier study export: {e}")))?;
                if ds.format != dataset::FORMAT {
                    return Err(AppError::invalid("that JSON is not a Dossier study export"));
                }
                Ok(ds)
            }
        }
    })
    .await??;
    state
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let rep = dataset_write::write(&tx, &ds, &today)?;
            tx.commit()?;
            Ok(rep)
        })
        .await
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub path: String,
    pub bytes: usize,
}

#[tauri::command]
#[specta::specta]
pub async fn study_export_json(state: State<'_, AppState>, path: String) -> AppResult<ExportResult> {
    let p = PathBuf::from(&path);
    if !p.is_absolute() || !p.parent().is_some_and(Path::is_dir) {
        return Err(AppError::invalid("choose where to save with the picker"));
    }
    let snapshot = state.db.call(|c| dataset::read(c)).await?;
    let bytes = serde_json::to_vec_pretty(&snapshot)?;
    let len = bytes.len();
    tokio::fs::write(&p, bytes).await?;
    Ok(ExportResult { path, bytes: len })
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TimezoneInfo {
    pub system: Option<String>,
    pub configured: Option<String>,
    pub effective: String,
    pub zones: Vec<&'static str>,
}

#[tauri::command]
#[specta::specta]
pub async fn study_timezone_info(state: State<'_, AppState>) -> AppResult<TimezoneInfo> {
    state
        .db
        .call(|c| {
            Ok(TimezoneInfo {
                system: settings::system_timezone(),
                configured: settings::configured_timezone(c),
                effective: settings::effective_timezone(c).name().to_string(),
                zones: chrono_tz::TZ_VARIANTS.iter().map(|z| z.name()).collect(),
            })
        })
        .await
}

/// Change the timezone or the reminders switch; only the fields sent are written.
#[tauri::command]
#[specta::specta]
pub async fn study_settings_patch(state: State<'_, AppState>, patch: settings::StudySettingsPatch) -> AppResult<settings::StudySettings> {
    let zone_sent = patch.timezone.is_some();
    let saved = state.db.call(move |c| settings::patch(c, &patch)).await?;
    // Block times are local to the zone, so the Google copy follows.
    if zone_sent {
        super::gcal_sync::request(&state.db);
    }
    Ok(saved)
}
