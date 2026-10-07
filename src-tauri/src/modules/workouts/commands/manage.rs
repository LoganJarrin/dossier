//! Preferences, the training profile and the habits list.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::State;

use super::{day, key, number, text};
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;
use crate::modules::workouts::calc::gain::training_profile;
use crate::modules::workouts::model::{Habit, TrainingProfile};
use crate::modules::workouts::repo::cache::load_cached;
use crate::modules::workouts::repo::load::load_habits;
use crate::modules::workouts::repo::profile::save_profile;
use crate::modules::workouts::repo::{habits, settings};

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TrainingSettings {
    pub autofill: bool,
    /// rest timer length after a completed set; 0 disables it
    pub rest_seconds: i64,
}

/// The settings to change; a field left out stays as it is.
#[derive(Deserialize, Default, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TrainingSettingsPatch {
    pub autofill: Option<bool>,
    pub rest_seconds: Option<i64>,
}

fn load_settings(c: &Connection) -> AppResult<TrainingSettings> {
    Ok(TrainingSettings {
        autofill: settings::get_bool(c, settings::AUTOFILL)?.unwrap_or(false),
        rest_seconds: settings::get(c, settings::REST_SECONDS)?.and_then(|v| v.as_i64()).unwrap_or(120),
    })
}

/// Write the fields the patch carries and nothing else, so two changes made
/// in quick succession cannot overwrite each other.
fn patch_settings(c: &Connection, patch: &TrainingSettingsPatch) -> AppResult<TrainingSettings> {
    if let Some(seconds) = patch.rest_seconds {
        number(seconds as f64, 0.0, 900.0, "Rest timer (seconds)")?;
    }
    if let Some(autofill) = patch.autofill {
        settings::set(c, settings::AUTOFILL, &Value::Bool(autofill))?;
    }
    if let Some(seconds) = patch.rest_seconds {
        settings::set(c, settings::REST_SECONDS, &Value::from(seconds))?;
    }
    load_settings(c)
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_settings_get(state: State<'_, AppState>) -> AppResult<TrainingSettings> {
    state.db.call(|c| load_settings(c)).await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_settings_patch(state: State<'_, AppState>, patch: TrainingSettingsPatch) -> AppResult<TrainingSettings> {
    state.db.call(move |c| patch_settings(c, &patch)).await
}

/// "Training since" and the weekly gain target (falls back to defaults).
#[tauri::command]
#[specta::specta]
pub async fn workouts_profile_get(state: State<'_, AppState>, today: String) -> AppResult<TrainingProfile> {
    day(&today)?;
    state.db.call(move |c| Ok(training_profile(&*load_cached(c)?, &today))).await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_profile_set(state: State<'_, AppState>, profile: TrainingProfile) -> AppResult<()> {
    day(&profile.since)?;
    number(profile.target_weekly_gain, -2.0, 2.0, "Weekly gain target (kg)")?;
    state
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            save_profile(&tx, &profile)?;
            tx.commit()?;
            crate::modules::workouts::repo::cache::mark_changed();
            Ok(())
        })
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_habits(state: State<'_, AppState>) -> AppResult<Vec<Habit>> {
    state.db.call(|c| load_habits(c)).await
}

#[derive(Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct HabitInput {
    /// None creates a new habit
    pub id: Option<String>,
    pub name: String,
    pub detail: String,
    pub schedule: String,
    pub archived: bool,
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_habit_upsert(state: State<'_, AppState>, habit: HabitInput) -> AppResult<String> {
    let name = habit.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::invalid("Give the habit a name"));
    }
    text(&name, 60, "A habit name")?;
    text(&habit.detail, 300, "A habit detail")?;
    if habit.schedule != "daily" && habit.schedule != "training" {
        return Err(AppError::invalid("Schedule must be daily or training"));
    }
    if let Some(id) = &habit.id {
        key(id, "Habit id")?;
    }
    state
        .db
        .call(move |c| {
            let id = match habit.id {
                Some(id) => {
                    if !habits::update_habit(c, &id, &name, &habit.detail, &habit.schedule, habit.archived)? {
                        return Err(AppError::not_found("That habit"));
                    }
                    id
                }
                None => {
                    let id = format!("h-{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
                    habits::insert_habit(c, &id, &name, &habit.detail, &habit.schedule)?;
                    id
                }
            };
            Ok(id)
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(autofill: Option<bool>, rest_seconds: Option<i64>) -> TrainingSettingsPatch {
        TrainingSettingsPatch { autofill, rest_seconds }
    }

    #[test]
    fn a_settings_patch_writes_only_the_fields_it_carries() {
        let c = crate::modules::test_conn();
        assert_eq!(load_settings(&c).unwrap(), TrainingSettings { autofill: false, rest_seconds: 120 });
        let after = patch_settings(&c, &patch(Some(true), None)).unwrap();
        assert_eq!(after, TrainingSettings { autofill: true, rest_seconds: 120 });
        let after = patch_settings(&c, &patch(None, Some(90))).unwrap();
        assert_eq!(after, TrainingSettings { autofill: true, rest_seconds: 90 }, "the rest timer change keeps the autofill change before it");
        assert_eq!(patch_settings(&c, &TrainingSettingsPatch::default()).unwrap(), after);
    }

    #[test]
    fn a_refused_settings_patch_writes_nothing() {
        let c = crate::modules::test_conn();
        assert!(patch_settings(&c, &patch(Some(true), Some(901))).is_err());
        assert!(patch_settings(&c, &patch(None, Some(-1))).is_err());
        assert_eq!(load_settings(&c).unwrap(), TrainingSettings { autofill: false, rest_seconds: 120 });
    }
}
