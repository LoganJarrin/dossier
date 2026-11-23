//! Read-only analytics views over the dataset: strength, exercise history,
//! weekly review, gain, history list and the Home overview.

use serde::Serialize;

use crate::modules::workouts::calc::body::{weight_on_date, weight_trend};
use crate::modules::workouts::calc::dates;
use crate::modules::workouts::calc::diet::{diet_targets, meal_totals, MealTotals, Targets};
use crate::modules::workouts::calc::gain::{adjusted_gain, training_profile, GainEstimate};
use crate::modules::workouts::calc::program::{day_on, effective_program};
use crate::modules::workouts::calc::review::{
    consistency, has_activity, sessions_logged, week_sessions, week_summary, weekly_muscle_sets, weekly_volume,
    DayCell, MuscleSets, WeekSessions, WeekSummary, WeekVolume,
};
use crate::modules::workouts::calc::sets::{workout_progress, WorkoutProgress};
use crate::modules::workouts::calc::strength::{best_session, exercise_history, history_with_prs, ExSession, HistoryPoint};
use crate::modules::workouts::model::{Dataset, DayLog, Exercise, LoadMode, TrainingProfile};
use crate::modules::workouts::view::day::{habit_views, HabitView};

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StrengthRow {
    pub key: String,
    pub name: String,
    pub day_title: String,
    pub mode: LoadMode,
    pub sessions: usize,
    pub best: Option<ExSession>,
    pub last: Option<ExSession>,
}

/// Every exercise in the split effective on `date`, with its strength summary.
pub fn strength(data: &Dataset, date: &str) -> Vec<StrengthRow> {
    let mut out: Vec<StrengthRow> = Vec::new();
    for d in effective_program(data, date) {
        for e in &d.exercises {
            if out.iter().any(|r| r.key == e.id) {
                continue;
            }
            let h = exercise_history(data, e);
            out.push(StrengthRow {
                key: e.id.clone(),
                name: e.name.clone(),
                day_title: d.title.clone(),
                mode: e.mode,
                sessions: h.len(),
                best: best_session(&h).cloned(),
                last: h.last().cloned(),
            });
        }
    }
    out
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExerciseHistory {
    pub key: String,
    pub name: String,
    pub mode: LoadMode,
    pub points: Vec<HistoryPoint>,
    pub best: Option<ExSession>,
}

/// The exercise as the split in effect on `date` has it, else its latest version.
fn find_exercise(data: &Dataset, k: &str, date: &str) -> Option<Exercise> {
    let in_effect = effective_program(data, date).iter().flat_map(|d| d.exercises.iter()).find(|e| e.id == k);
    in_effect
        .or_else(|| data.versions.iter().rev().flat_map(|v| v.program.iter()).flat_map(|d| d.exercises.iter()).find(|e| e.id == k))
        .cloned()
}

pub fn history_of(data: &Dataset, exercise_key: &str, date: &str) -> Option<ExerciseHistory> {
    let ex = find_exercise(data, exercise_key, date)?;
    let h = exercise_history(data, &ex);
    Some(ExerciseHistory {
        key: ex.id.clone(),
        name: ex.name.clone(),
        mode: ex.mode,
        points: history_with_prs(&h),
        best: best_session(&h).cloned(),
    })
}

#[derive(Serialize, specta::Type)]
#[serde(rename = "TrainingWeekReview")]
#[serde(rename_all = "camelCase")]
pub struct WeekReview {
    pub summary: WeekSummary,
    pub muscles: Vec<MuscleSets>,
    pub protein_target: f64,
    pub volume_by_week: Vec<WeekVolume>,
}

pub fn week_review(data: &Dataset, end: &str, weeks: i64) -> WeekReview {
    WeekReview {
        summary: week_summary(data, end),
        muscles: weekly_muscle_sets(data, end),
        protein_target: diet_targets(&data.diets, end).protein,
        volume_by_week: weekly_volume(data, end, weeks),
    }
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GainView {
    pub gain: GainEstimate,
    pub training: TrainingProfile,
    pub sessions_logged: i64,
    pub scale_change: Option<f64>,
    pub targets: Targets,
}

/// Rolling gain estimate over the last `weeks` weeks.
pub fn gain(data: &Dataset, today: &str, weeks: i64) -> GainView {
    GainView {
        gain: adjusted_gain(data, today, weeks),
        training: training_profile(data, today),
        sessions_logged: sessions_logged(data),
        scale_change: weight_trend(data).total_change,
        targets: diet_targets(&data.diets, today),
    }
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRow {
    pub date: String,
    pub pretty: String,
    pub title: String,
    pub rest: bool,
    pub progress: WorkoutProgress,
    pub protein: f64,
    pub vacation: bool,
}

/// Dates with activity on or after "training since", newest first.
pub fn history_dates(data: &Dataset) -> Vec<HistoryRow> {
    let since = data.profile.as_ref().map(|p| p.since.clone()).unwrap_or_default();
    let mut out: Vec<HistoryRow> = data
        .logs
        .iter()
        .filter(|(d, _)| d.as_str() >= since.as_str())
        .filter(|(d, l)| has_activity(data, d) || l.vacation)
        .map(|(d, l)| {
            let day = day_on(data, d);
            HistoryRow {
                date: d.clone(),
                pretty: dates::pretty(d),
                title: day.title.clone(),
                rest: day.exercises.is_empty(),
                progress: workout_progress(l, &day),
                protein: meal_totals(data, l).protein,
                vacation: l.vacation,
            }
        })
        .collect();
    out.reverse();
    out
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub title: String,
    pub rest: bool,
    pub vacation: bool,
    pub progress: WorkoutProgress,
    pub totals: MealTotals,
    pub targets: Targets,
    pub habits: Vec<HabitView>,
    pub bodyweight: Option<f64>,
    pub training: TrainingProfile,
    /// this calendar week's sessions vs scheduled
    pub week: WeekSessions,
    /// rolling estimate over the last 8 weeks
    pub gain: GainEstimate,
    /// the last 8 Monday-start weeks through this Sunday, oldest first
    pub strip: Vec<DayCell>,
}

/// Weeks shown by the Home "Consistency" widget (strip and gain estimate).
const OVERVIEW_WEEKS: i64 = 8;

/// Compact data for the Home widgets.
pub fn overview(data: &Dataset, today: &str) -> Overview {
    let empty = DayLog::empty(today);
    let log = data.logs.get(today).unwrap_or(&empty);
    let d = day_on(data, today);
    let monday = dates::week_start(today);
    let strip_from = dates::add_days(&monday, -7 * (OVERVIEW_WEEKS - 1));
    Overview {
        title: d.title.clone(),
        rest: d.exercises.is_empty(),
        vacation: log.vacation,
        progress: workout_progress(log, &d),
        totals: meal_totals(data, log),
        targets: diet_targets(&data.diets, today),
        habits: habit_views(data, log, !d.exercises.is_empty()),
        bodyweight: weight_on_date(data, today),
        training: training_profile(data, today),
        week: week_sessions(data, today),
        gain: adjusted_gain(data, today, OVERVIEW_WEEKS),
        strip: consistency(data, &strip_from, &dates::add_days(&monday, 6), today),
    }
}
