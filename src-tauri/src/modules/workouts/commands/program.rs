//! Program editor (date-versioned). Rotation lives in `rotation.rs`.

use std::time::Duration;

use serde::Serialize;
use tauri::State;

use super::day;
use crate::core::error::{AppError, AppResult};
use crate::core::llm::LlmOptions;
use crate::core::llm_guard;
use crate::core::AppState;
use crate::modules::workouts::calc::program::{muscle_of, program_at, version_from_at};
use crate::modules::workouts::model::WorkoutDay;
use crate::modules::workouts::names::MUSCLES;
use crate::modules::workouts::program::ask::{self, AskResult};
use crate::modules::workouts::program::plan::MatchOverride;
use crate::modules::workouts::program::routine::{self, Preview, ProgramText};
use crate::modules::workouts::program::{self, ProgramOp};
use crate::modules::workouts::repo::program as repo;

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ProgramView {
    pub from: Option<String>,
    pub days: Vec<WorkoutDay>,
    pub muscles: Vec<&'static str>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct VersionSummary {
    pub from: String,
    pub days: usize,
    pub exercises: usize,
    pub sets: i64,
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_program_get(state: State<'_, AppState>, date: String) -> AppResult<ProgramView> {
    day(&date)?;
    state
        .db
        .call(move |c| {
            let versions = repo::load_versions(c)?;
            Ok(ProgramView {
                from: version_from_at(&versions, &date),
                // resolve default muscles (MUSCLE_BY_ID) so the editor shows them
                days: program_at(&versions, &date)
                    .iter()
                    .cloned()
                    .map(|mut d| {
                        for e in &mut d.exercises {
                            e.muscle = Some(muscle_of(e));
                        }
                        d
                    })
                    .collect(),
                muscles: MUSCLES.to_vec(),
            })
        })
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_program_versions(state: State<'_, AppState>) -> AppResult<Vec<VersionSummary>> {
    state
        .db
        .call(|c| {
            Ok(repo::load_versions(c)?
                .into_iter()
                .map(|v| VersionSummary {
                    days: v.program.len(),
                    exercises: v.program.iter().map(|d| d.exercises.len()).sum(),
                    sets: v.program.iter().flat_map(|d| d.exercises.iter()).map(|e| e.sets).sum(),
                    from: v.from,
                })
                .collect())
        })
        .await
}

/// Edit the split from `today` forward (forks a version dated today if needed).
/// Returns the new exercise's key for an `add`, the new day's id for an
/// `add_day`, else null.
#[tauri::command]
#[specta::specta]
pub async fn workouts_program_edit(state: State<'_, AppState>, today: String, op: ProgramOp) -> AppResult<Option<String>> {
    state.db.call(move |c| program::edit_keyed(c, &today, &op)).await
}

/// The program in effect today as routine text, with the id to save it against.
#[tauri::command]
#[specta::specta]
pub async fn workouts_program_text(state: State<'_, AppState>, today: String) -> AppResult<ProgramText> {
    state.db.read(move |c| routine::program_text(c, &today)).await
}

/// What saving `text` would change, or its line errors. `overrides` corrects
/// how lines were matched to existing exercises.
#[tauri::command]
#[specta::specta]
pub async fn workouts_program_preview(
    state: State<'_, AppState>,
    today: String,
    text: String,
    overrides: Option<Vec<MatchOverride>>,
) -> AppResult<Preview> {
    state.db.read(move |c| routine::preview(c, &today, &text, &overrides.unwrap_or_default())).await
}

/// Save routine text as the program from today on, as one new version.
/// Refused when the program changed since `base_version_id` was read.
#[tauri::command]
#[specta::specta]
pub async fn workouts_program_apply_text(
    state: State<'_, AppState>,
    today: String,
    text: String,
    base_version_id: String,
    overrides: Option<Vec<MatchOverride>>,
) -> AppResult<()> {
    state
        .db
        .call(move |c| routine::apply_text(c, &today, &text, &base_version_id, &overrides.unwrap_or_default()))
        .await
}

const ASK_TASK: &str = "workouts.program_ask";

/// Change the routine in plain words: the model rewrites the routine text
/// and this returns its text with the preview, for the owner to review and
/// save in the text editor. Nothing is applied. Line errors in the model's
/// text come back in the preview.
#[tauri::command]
#[specta::specta]
pub async fn workouts_program_ask(state: State<'_, AppState>, today: String, request: String) -> AppResult<AskResult> {
    let request = ask::check_request(&request)?;
    day(&today)?;
    let t = today.clone();
    let current = state.db.read(move |c| routine::program_text(c, &t)).await?;
    let _guard = llm_guard::one_at_a_time(ASK_TASK).await;
    // the whole routine comes back, so leave room for a long one
    let opts = LlmOptions { max_tokens: 12_000, timeout: Some(Duration::from_secs(240)), ..Default::default() };
    let text = llm_guard::complete(ASK_TASK, true, &ask::system(), &ask::build_prompt(&current.text, &request), &opts, ask::clean)
        .await
        .map_err(|e| AppError::External(format!("Couldn't get a revised routine from the model: {e}")))?
        .ok_or_else(|| AppError::External("The model sent back no routine. Try wording the request differently.".into()))?;
    let preview_text = text.clone();
    let preview = state.db.read(move |c| routine::preview(c, &today, &preview_text, &[])).await?;
    Ok(AskResult { text, base_version_id: current.base_version_id, preview })
}
