//! Data-driven muscle-gain estimate (progress `adjustedGain`), made open-ended:
//! the same quality factors over a rolling window instead of a fixed block.

use serde::Serialize;

use super::body::weight_trend;
use super::dates;
use super::diet::{ate, diet_targets, meal_totals};
use super::program::{day_on, effective_program};
use super::round_to;
use super::sets::{sets_done, trained};
use super::strength::exercise_history;
use crate::modules::workouts::model::{Dataset, TrainingProfile, DEFAULT_WEEKLY_GAIN};

/// progress's reference rate: 2.5 kg of muscle over its 55-day program, kept as
/// a per-day rate with no cap (training is open-ended now).
pub const GAIN_KG_PER_DAY: f64 = 2.5 / 55.0;
pub const DEFAULT_GAIN_WEEKS: i64 = 8;

/// The stored profile, else "since the first log" (or today) with the default target.
pub fn training_profile(data: &Dataset, today: &str) -> TrainingProfile {
    match &data.profile {
        Some(p) => p.clone(),
        None => TrainingProfile {
            since: data.logs.keys().next().cloned().unwrap_or_else(|| today.to_string()),
            target_weekly_gain: DEFAULT_WEEKLY_GAIN,
        },
    }
}

/// First day of the `weeks`-week window ending today, never before "training since".
pub fn window_start(data: &Dataset, today: &str, weeks: i64) -> String {
    let from = dates::add_days(today, -(weeks.max(1) * 7 - 1));
    let since = training_profile(data, today).since;
    if since.as_str() > from.as_str() && since.as_str() <= today {
        since
    } else {
        from
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct GainFactors {
    pub adherence: f64,
    pub completion: f64,
    pub protein: f64,
    pub surplus: f64,
    pub overload: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GainEstimate {
    /// window length requested (weeks) and the days it actually covered
    pub weeks: i64,
    pub days: i64,
    pub lo: f64,
    pub hi: f64,
    pub point: f64,
    pub quality: f64,
    pub factors: GainFactors,
}

pub fn surplus_factor(rate: Option<f64>, target: f64) -> f64 {
    match rate {
        None => 0.7,
        Some(r) if r >= target * 0.5 => 1.0,
        Some(r) if r >= 0.0 => 0.7,
        Some(_) => 0.4,
    }
}

/// 1.0 when every tracked lift progresses within `from..=today`, down to 0.85
/// when none do.
pub fn overload_factor(data: &Dataset, from: &str, today: &str) -> f64 {
    let (mut improved, mut tracked) = (0.0, 0.0);
    for day in effective_program(data, today) {
        for ex in &day.exercises {
            let h: Vec<_> = exercise_history(data, ex)
                .into_iter()
                .filter(|p| p.date.as_str() >= from && p.date.as_str() <= today)
                .collect();
            if h.len() >= 2 {
                tracked += 1.0;
                if h[h.len() - 1].score >= h[0].score {
                    improved += 1.0;
                }
            }
        }
    }
    if tracked == 0.0 {
        1.0
    } else {
        0.85 + 0.15 * (improved / tracked)
    }
}

/// Rolling muscle-gain estimate over the last `weeks` weeks (clamped to
/// "training since"): progress's quality formula over that window, times the
/// reference per-day rate for the days covered.
pub fn adjusted_gain(data: &Dataset, today: &str, weeks: i64) -> GainEstimate {
    let profile = training_profile(data, today);
    let from = window_start(data, today, weeks);
    let days = (dates::days_between(&from, today) + 1).max(0);

    let (mut sched, mut done_sessions, mut sets_sched, mut sets_done_n) = (0.0, 0.0, 0.0, 0.0);
    let (mut protein_sum, mut protein_target_sum) = (0.0, 0.0);
    for d in dates::range(&from, today, 800) {
        let log = data.logs.get(&d);
        if log.is_some_and(|l| l.vacation) {
            continue;
        }
        let day = day_on(data, &d);
        if !day.exercises.is_empty() {
            sched += 1.0;
            if let Some(l) = log.filter(|l| trained(l, &day)) {
                done_sessions += 1.0;
                for e in &day.exercises {
                    sets_sched += e.sets as f64;
                    if !l.skipped.contains(&e.id) {
                        sets_done_n += sets_done(l, e) as f64;
                    }
                }
            }
        }
        if let Some(l) = log {
            let t = meal_totals(data, l);
            if ate(&t) {
                protein_sum += t.protein;
                protein_target_sum += diet_targets(&data.diets, &d).protein;
            }
        }
    }

    let adherence = if sched > 0.0 { done_sessions / sched } else { 1.0 };
    let completion = if sets_sched > 0.0 { (sets_done_n / sets_sched).min(1.0) } else { 1.0 };
    let protein =
        if protein_target_sum > 0.0 { (protein_sum / protein_target_sum).min(1.0) } else { 0.8 };
    let surplus = surplus_factor(weight_trend(data).rate_per_week, profile.target_weekly_gain);
    let overload = overload_factor(data, &from, today);

    let training = 0.5 * adherence + 0.5 * completion;
    let base = (training * 0.55 + protein * 0.25 + surplus * 0.2).clamp(0.0, 1.0);
    let quality = (base * overload).clamp(0.0, 1.0);
    let point = GAIN_KG_PER_DAY * days as f64 * quality;

    GainEstimate {
        weeks: weeks.max(1),
        days,
        lo: round_to(point * 0.85, 2),
        hi: round_to(point * 1.15, 2),
        point: round_to(point, 2),
        quality: round_to(quality, 2),
        factors: GainFactors {
            adherence: round_to(adherence, 2),
            completion: round_to(completion, 2),
            protein: round_to(protein, 2),
            surplus: round_to(surplus, 2),
            overload: round_to(overload, 2),
        },
    }
}
