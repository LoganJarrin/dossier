//! Bodyweight: carry-forward, trend rates and coaching copy.

use serde::Serialize;

use super::dates;
use crate::modules::workouts::model::{Dataset, WeightEntry};

/// Carry-forward weight: the latest entry on or before `date`.
pub fn weight_on_date(data: &Dataset, date: &str) -> Option<f64> {
    entry_on_or_before(&data.weights, date).map(|w| w.kg)
}

/// The date the carried-forward weight was set.
pub fn weight_since_date(data: &Dataset, date: &str) -> Option<String> {
    entry_on_or_before(&data.weights, date).map(|w| w.date.clone())
}

fn entry_on_or_before<'a>(ws: &'a [WeightEntry], date: &str) -> Option<&'a WeightEntry> {
    let mut best: Option<&WeightEntry> = None;
    for w in ws {
        if w.date.as_str() <= date && best.is_none_or(|b| w.date > b.date) {
            best = Some(w);
        }
    }
    best
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WeightTrend {
    pub latest: Option<f64>,
    pub start: Option<f64>,
    /// progress's figure: (last − first) over the whole logged span, per week
    pub rate_per_week: Option<f64>,
    pub total_change: Option<f64>,
}

/// progress `weightTrend`: first/last entries over the logged span.
pub fn weight_trend(data: &Dataset) -> WeightTrend {
    let mut ws = data.weights.clone();
    ws.sort_by(|a, b| a.date.cmp(&b.date));
    let (Some(first), Some(last)) = (ws.first(), ws.last()) else {
        return WeightTrend::default();
    };
    if ws.len() == 1 {
        return WeightTrend {
            latest: Some(last.kg),
            start: Some(first.kg),
            rate_per_week: None,
            total_change: Some(0.0),
        };
    }
    let days = dates::days_between(&first.date, &last.date) as f64;
    let total = last.kg - first.kg;
    WeightTrend {
        latest: Some(last.kg),
        start: Some(first.kg),
        rate_per_week: if days > 0.0 { Some(total / days * 7.0) } else { None },
        total_change: Some(total),
    }
}

pub const FIT_WINDOW_DAYS: i64 = 21;
pub const EMA_DAYS: f64 = 7.0;

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Fit {
    pub rate_per_week: f64,
    /// window start and end, with the fitted line's value at each
    pub from: String,
    pub to: String,
    pub kg_from: f64,
    pub kg_to: f64,
}

/// Least-squares line over entries in the 21 days ending at `end`. Needs at
/// least three entries spanning a week, else `None`.
pub fn fit(data: &Dataset, end: &str) -> Option<Fit> {
    let start = dates::add_days(end, -(FIT_WINDOW_DAYS - 1));
    let pts: Vec<(f64, f64)> = data
        .weights
        .iter()
        .filter(|w| w.date.as_str() >= start.as_str() && w.date.as_str() <= end)
        .map(|w| (dates::days_between(&start, &w.date) as f64, w.kg))
        .collect();
    if pts.len() < 3 {
        return None;
    }
    let lo = pts.iter().map(|p| p.0).fold(f64::MAX, f64::min);
    let hi = pts.iter().map(|p| p.0).fold(f64::MIN, f64::max);
    if hi - lo < 7.0 {
        return None;
    }
    let n = pts.len() as f64;
    let mx = pts.iter().map(|p| p.0).sum::<f64>() / n;
    let my = pts.iter().map(|p| p.1).sum::<f64>() / n;
    let sxy: f64 = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    let sxx: f64 = pts.iter().map(|p| (p.0 - mx).powi(2)).sum();
    if sxx == 0.0 {
        return None;
    }
    let slope = sxy / sxx;
    let at = |x: f64| my + slope * (x - mx);
    Some(Fit {
        rate_per_week: slope * 7.0,
        from: dates::add_days(&start, lo as i64),
        to: dates::add_days(&start, hi as i64),
        kg_from: at(lo),
        kg_to: at(hi),
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WeightPoint {
    pub date: String,
    pub kg: f64,
    /// 7-day exponential moving average (time-aware: gaps decay per day)
    pub ema: f64,
}

/// Logged entries with a time-aware 7-day EMA (alpha per elapsed day).
pub fn ema_series(data: &Dataset) -> Vec<WeightPoint> {
    let alpha = 2.0 / (EMA_DAYS + 1.0);
    let mut out: Vec<WeightPoint> = Vec::with_capacity(data.weights.len());
    let mut prev: Option<(String, f64)> = None;
    for w in &data.weights {
        let ema = match &prev {
            None => w.kg,
            Some((d, e)) => {
                let gap = dates::days_between(d, &w.date).max(1) as i32;
                let k = 1.0 - (1.0 - alpha).powi(gap);
                e + k * (w.kg - e)
            }
        };
        prev = Some((w.date.clone(), ema));
        out.push(WeightPoint { date: w.date.clone(), kg: w.kg, ema });
    }
    out
}

/// Coaching copy from the weekly rate vs target (progress `weightFeedback`).
pub fn weight_feedback(rate: Option<f64>, target: f64) -> &'static str {
    match rate {
        None => "Log a few days to get a trend.",
        Some(r) if r > target + 0.25 => "Gaining fast — pull half a cup of rice.",
        Some(r) if r < target - 0.2 => "Stalling — add the rice back or a banana.",
        Some(_) => "Dialed. Hold the line.",
    }
}
