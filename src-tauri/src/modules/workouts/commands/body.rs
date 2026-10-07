//! Bodyweight log and trend summary.

use serde::Serialize;
use tauri::State;

use super::{day, number};
use crate::core::error::AppResult;
use crate::core::AppState;
use crate::modules::workouts::calc::body::{
    ema_series, fit, weight_feedback, weight_on_date, weight_since_date, weight_trend, Fit,
    WeightPoint, WeightTrend, FIT_WINDOW_DAYS,
};
use crate::modules::workouts::calc::gain::training_profile;
use crate::modules::workouts::repo::{cache::load_cached, logs};

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BodySummary {
    pub points: Vec<WeightPoint>,
    /// carry-forward weight today
    pub current: Option<f64>,
    pub current_since: Option<String>,
    /// progress's first→last figure
    pub legacy: WeightTrend,
    /// least-squares line over the last 21 days
    pub fit: Option<Fit>,
    pub fit_window_days: i64,
    /// the rate the coaching copy uses: the fit when available, else legacy
    pub rate_per_week: Option<f64>,
    pub target_weekly_gain: f64,
    pub feedback: &'static str,
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_bodyweight_set(state: State<'_, AppState>, date: String, kg: f64) -> AppResult<()> {
    day(&date)?;
    number(kg, 20.0, 400.0, "Bodyweight (kg)")?;
    state.db.call(move |c| logs::put_weight(c, &date, kg)).await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_bodyweight_delete(state: State<'_, AppState>, date: String) -> AppResult<()> {
    day(&date)?;
    state.db.call(move |c| logs::delete_weight(c, &date)).await
}

#[tauri::command]
#[specta::specta]
pub async fn workouts_body_summary(state: State<'_, AppState>, today: String) -> AppResult<BodySummary> {
    day(&today)?;
    state
        .db
        .call(move |c| {
            let data = load_cached(c)?;
            let legacy = weight_trend(&data);
            let f = fit(&data, &today);
            let rate = f.as_ref().map(|f| f.rate_per_week).or(legacy.rate_per_week);
            let target = training_profile(&data, &today).target_weekly_gain;
            Ok(BodySummary {
                points: ema_series(&data),
                current: weight_on_date(&data, &today),
                current_since: weight_since_date(&data, &today),
                legacy,
                fit: f,
                fit_window_days: FIT_WINDOW_DAYS,
                rate_per_week: rate,
                target_weekly_gain: target,
                feedback: weight_feedback(rate, target),
            })
        })
        .await
}
