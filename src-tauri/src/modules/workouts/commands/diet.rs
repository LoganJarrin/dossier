//! Meals, off-plan foods, saved foods and editable diet plans.

use serde::Deserialize;
use tauri::State;

use super::{day, key, number, text};
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;
use crate::modules::workouts::model::{DietVersion, FoodEntry, Meal};
use crate::modules::workouts::repo::{diet as diet_repo, logs};

#[derive(Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FoodInput {
    pub name: String,
    pub protein: f64,
    pub calories: f64,
}

fn food_entry(id: String, f: &FoodInput) -> AppResult<FoodEntry> {
    let name = f.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::invalid("Give the food a name"));
    }
    text(&name, 120, "A food name")?;
    number(f.protein, 0.0, 1000.0, "Protein (g)")?;
    number(f.calories, 0.0, 20000.0, "Calories")?;
    Ok(FoodEntry { id, name, protein: f.protein, calories: f.calories })
}

fn food_id(id: &str) -> AppResult<()> {
    if id.is_empty() || id.chars().count() > 200 || id.chars().any(char::is_control) {
        return Err(AppError::invalid("Unknown food id"));
    }
    Ok(())
}

/// progress TOGGLE_MEAL / SET_MEAL_SKIP: status "eaten" | "skipped" | null.
#[tauri::command]
#[specta::specta]
pub async fn workouts_set_meal(
    state: State<'_, AppState>,
    date: String,
    meal_key: String,
    status: Option<String>,
) -> AppResult<()> {
    day(&date)?;
    key(&meal_key, "Meal key")?;
    if let Some(s) = status.as_deref() {
        if s != "eaten" && s != "skipped" {
            return Err(AppError::invalid("Meal status must be eaten or skipped"));
        }
    }
    state.db.call(move |c| logs::put_meal_status(c, &date, &meal_key, status.as_deref())).await
}

/// An alternative eaten instead of the planned meal; null clears it.
#[tauri::command]
#[specta::specta]
pub async fn workouts_set_meal_alt(
    state: State<'_, AppState>,
    date: String,
    meal_key: String,
    alt: Option<FoodInput>,
) -> AppResult<()> {
    day(&date)?;
    key(&meal_key, "Meal key")?;
    let entry = alt.map(|a| food_entry(meal_key.clone(), &a)).transpose()?;
    state
        .db
        .call(move |c| match entry {
            Some(e) => logs::put_meal_alt(c, &date, &meal_key, &e),
            None => logs::clear_meal_alt(c, &date, &meal_key),
        })
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_add_food(
    state: State<'_, AppState>,
    date: String,
    food: FoodInput,
    save: bool,
) -> AppResult<FoodEntry> {
    day(&date)?;
    let entry = food_entry(uuid::Uuid::new_v4().to_string(), &food)?;
    state
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            logs::add_food(&tx, &date, &entry)?;
            if save {
                let slug = entry.name.to_lowercase().split_whitespace().collect::<Vec<_>>().join("-");
                logs::save_food(&tx, &FoodEntry { id: format!("s_{slug}"), ..entry.clone() })?;
            }
            tx.commit()?;
            crate::modules::workouts::repo::cache::mark_changed();
            Ok(entry)
        })
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_remove_food(state: State<'_, AppState>, id: String) -> AppResult<()> {
    food_id(&id)?;
    state.db.call(move |c| logs::remove_food(c, &id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_saved_foods(state: State<'_, AppState>) -> AppResult<Vec<FoodEntry>> {
    state.db.call(|c| logs::load_saved_foods(c)).await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_save_food(state: State<'_, AppState>, food: FoodInput) -> AppResult<bool> {
    let entry = food_entry(format!("s_{}", uuid::Uuid::new_v4().simple()), &food)?;
    state.db.call(move |c| logs::save_food(c, &entry)).await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_delete_saved_food(state: State<'_, AppState>, id: String) -> AppResult<()> {
    food_id(&id)?;
    state.db.call(move |c| logs::delete_saved_food(c, &id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_diet_versions(state: State<'_, AppState>) -> AppResult<Vec<DietVersion>> {
    state.db.call(|c| diet_repo::load_diets(c)).await
}

fn check_meal(m: &Meal) -> AppResult<()> {
    key(&m.id, "Meal key")?;
    if m.name.trim().is_empty() {
        return Err(AppError::invalid("Every meal needs a name"));
    }
    text(&m.name, 80, "A meal name")?;
    text(&m.time, 200, "A meal time hint")?;
    if m.components.len() > 40 {
        return Err(AppError::invalid("A meal is limited to 40 components"));
    }
    for comp in &m.components {
        text(comp, 200, "A component")?;
    }
    number(m.calories, 0.0, 20000.0, "Calories")?;
    number(m.protein, 0.0, 1000.0, "Protein (g)")
}

/// Create or replace the diet plan effective from `version.from`. Past days
/// keep whichever plan was in effect for them.
#[tauri::command]
#[specta::specta]
pub async fn workouts_upsert_diet_version(state: State<'_, AppState>, version: DietVersion) -> AppResult<()> {
    day(&version.from)?;
    text(&version.label, 120, "A plan label")?;
    if version.meals.is_empty() || version.meals.len() > 12 {
        return Err(AppError::invalid("A plan has 1–12 meals"));
    }
    let mut ids: Vec<&str> = version.meals.iter().map(|m| m.id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.len() != version.meals.len() {
        return Err(AppError::invalid("Meal keys must be unique within a plan"));
    }
    version.meals.iter().try_for_each(check_meal)?;
    state
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            diet_repo::put_diet_version(&tx, &version)?;
            tx.commit()?;
            crate::modules::workouts::repo::cache::mark_changed();
            Ok(())
        })
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_delete_diet_version(state: State<'_, AppState>, from: String) -> AppResult<()> {
    day(&from)?;
    state
        .db
        .call(move |c| {
            if diet_repo::delete_diet_version(c, &from)? {
                Ok(())
            } else {
                Err(AppError::Conflict("The last diet plan can't be deleted".into()))
            }
        })
        .await
}
