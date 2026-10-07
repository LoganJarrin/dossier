//! The fully resolved day the logger renders (`workouts_get_day`).

use serde::Serialize;

use crate::modules::workouts::calc::body::{weight_on_date, weight_since_date};
use crate::modules::workouts::calc::dates;
use crate::modules::workouts::calc::diet::{diet_for_date, diet_targets, meal_totals, MealTotals, Targets};
use crate::modules::workouts::calc::gain::training_profile;
use crate::modules::workouts::calc::program::{
    effective_program, exercise_swap, muscle_of, scheme, version_from_at, workout_for_date,
};
use crate::modules::workouts::calc::review::habit_streak;
use crate::modules::workouts::calc::rotation::{pattern_id_of, pattern_statuses, PatternStatus};
use crate::modules::workouts::calc::sets::{
    progression, session_volume, set_complete, sets_done, workout_progress, Verdict, WorkoutProgress,
};
use crate::modules::workouts::calc::strength::{
    best_session, exercise_history, history_with_prs, is_pr_in, last_session_sets, ExSession,
    HistoryPoint,
};
use crate::modules::workouts::model::{
    Dataset, DayLog, Exercise, FoodEntry, HabitStatus, LoadMode, MealState, SetEntry, TrainingProfile,
};
use crate::modules::workouts::seed::cardio_note;

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SetView {
    pub idx: usize,
    pub weight: Option<f64>,
    pub reps: Option<i64>,
    pub skipped: bool,
    pub complete: bool,
    /// last session's entry at this index (autofill placeholder)
    pub placeholder: Option<SetEntry>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LastSession {
    pub date: String,
    pub sets: Vec<SetEntry>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExerciseView {
    pub key: String,
    pub name: String,
    pub display_name: String,
    pub scheme: String,
    pub sets: i64,
    pub rep_low: i64,
    pub rep_high: i64,
    pub mode: LoadMode,
    pub muscle: String,
    pub pattern: Option<String>,
    pub note: Option<String>,
    pub variants: Vec<String>,
    pub variant: String,
    pub swap: String,
    /// "day" | "ongoing" | null
    pub swap_kind: Option<&'static str>,
    pub skipped: bool,
    pub ex_note: String,
    pub entries: Vec<SetView>,
    pub done: i64,
    pub verdict: Verdict,
    pub pr: bool,
    pub last: Option<ExSession>,
    pub best: Option<ExSession>,
    pub history: Vec<HistoryPoint>,
    pub last_session: Option<LastSession>,
    pub pattern_status: Option<PatternStatus>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MealView {
    pub key: String,
    pub name: String,
    pub time: String,
    pub components: Vec<String>,
    pub calories: f64,
    pub protein: f64,
    pub snack: bool,
    /// "eaten" | "skipped" | "alt" | null
    pub status: Option<&'static str>,
    pub alt: Option<FoodEntry>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct HabitView {
    pub id: String,
    pub name: String,
    pub detail: String,
    pub schedule: String,
    pub status: Option<HabitStatus>,
    pub streak: i64,
    /// false for training-only habits on a rest day
    pub applies: bool,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ChecklistItem {
    pub label: String,
    pub done: bool,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BodyRef {
    pub kg: Option<f64>,
    pub since: Option<String>,
    pub explicit: bool,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DayView {
    pub date: String,
    pub pretty: String,
    pub day_id: String,
    pub title: String,
    pub tag: String,
    pub rest: bool,
    pub version_from: Option<String>,
    pub vacation: bool,
    pub notes: String,
    pub exercises: Vec<ExerciseView>,
    pub progress: WorkoutProgress,
    pub volume: f64,
    pub meals: Vec<MealView>,
    pub totals: MealTotals,
    pub targets: Targets,
    pub extras: Vec<FoodEntry>,
    pub habits: Vec<HabitView>,
    pub bodyweight: BodyRef,
    pub training: TrainingProfile,
    pub checklist: Vec<ChecklistItem>,
    pub autofill: bool,
    pub cardio_note: &'static str,
}

fn exercise_view(
    data: &Dataset,
    date: &str,
    log: &DayLog,
    ex: &Exercise,
    statuses: &[PatternStatus],
) -> ExerciseView {
    let raw = log.sets_of(&ex.id);
    let last_session = last_session_sets(data, ex, date);
    let entries = (0..ex.sets.max(0) as usize)
        .map(|i| {
            let s = raw.get(i).cloned().unwrap_or_default();
            SetView {
                idx: i,
                complete: set_complete(ex, &s),
                weight: s.weight,
                reps: s.reps,
                skipped: s.skipped,
                placeholder: last_session.and_then(|(_, arr)| arr.get(i).cloned()),
            }
        })
        .collect();
    let history = exercise_history(data, ex);
    let skipped = log.skipped.contains(&ex.id);
    let swap = exercise_swap(data, date, Some(log), ex);
    let per_day = log.swaps.get(&ex.id).is_some_and(|s| !s.is_empty());
    let variant = log.variant.get(&ex.id).cloned().unwrap_or_default();
    let display_name = if !swap.is_empty() {
        swap.clone()
    } else if !variant.is_empty() {
        variant.clone()
    } else {
        ex.name.clone()
    };
    let pid = pattern_id_of(&data.pools, ex);
    ExerciseView {
        key: ex.id.clone(),
        name: ex.name.clone(),
        display_name,
        scheme: scheme(ex),
        sets: ex.sets,
        rep_low: ex.rep_low,
        rep_high: ex.rep_high,
        mode: ex.mode,
        muscle: muscle_of(ex),
        pattern: ex.pattern.clone(),
        note: ex.note.clone(),
        variants: ex.variants.clone(),
        variant,
        swap_kind: if swap.is_empty() { None } else if per_day { Some("day") } else { Some("ongoing") },
        swap,
        skipped,
        ex_note: log.ex_notes.get(&ex.id).cloned().unwrap_or_default(),
        entries,
        done: sets_done(log, ex),
        verdict: progression(log, ex),
        pr: is_pr_in(&history, date),
        last: history.iter().filter(|h| h.date.as_str() < date).last().cloned(),
        best: best_session(&history).cloned(),
        history: history_with_prs(&history),
        last_session: last_session.map(|(d, arr)| LastSession { date: d.to_string(), sets: arr.to_vec() }),
        pattern_status: pid.and_then(|p| statuses.iter().find(|s| s.id == p).cloned()),
    }
}

fn meal_views(data: &Dataset, log: &DayLog) -> Vec<MealView> {
    diet_for_date(&data.diets, &log.date)
        .iter()
        .map(|m| {
            let (status, alt) = match log.meals.get(&m.id) {
                Some(MealState::Eaten) => (Some("eaten"), None),
                Some(MealState::Skipped) => (Some("skipped"), None),
                Some(MealState::Alt { alt }) => (Some("alt"), Some(alt.clone())),
                None => (None, None),
            };
            MealView {
                key: m.id.clone(),
                name: m.name.clone(),
                time: m.time.clone(),
                components: m.components.clone(),
                calories: m.calories,
                protein: m.protein,
                snack: m.snack,
                status,
                alt,
            }
        })
        .collect()
}

pub fn habit_views(data: &Dataset, log: &DayLog, training_day: bool) -> Vec<HabitView> {
    data.habits
        .iter()
        .filter(|h| !h.archived)
        .map(|h| HabitView {
            id: h.id.clone(),
            name: h.name.clone(),
            detail: h.detail.clone(),
            schedule: h.schedule.clone(),
            status: log.habits.get(&h.id).copied(),
            streak: habit_streak(data, &h.id, &log.date),
            applies: h.schedule != "training" || training_day,
        })
        .collect()
}

fn checklist(view: &DayView) -> Vec<ChecklistItem> {
    let mut out = Vec::new();
    if view.rest {
        out.push(ChecklistItem { label: "Full rest — recover".into(), done: true });
    } else {
        let p = view.progress;
        out.push(ChecklistItem { label: format!("Lift — {}", view.title), done: p.total > 0 && p.done >= p.total });
    }
    out.push(ChecklistItem {
        label: format!("Protein ≥ {}g", view.targets.protein),
        done: view.totals.protein >= view.targets.protein,
    });
    for h in view.habits.iter().filter(|h| h.applies) {
        let skipped = h.status == Some(HabitStatus::Skipped);
        let label = if skipped { format!("{} — skipped", h.name) } else { h.name.clone() };
        out.push(ChecklistItem { label, done: h.status.is_some() });
    }
    out
}

/// `date`'s day as the logger shows it, read from the database.
pub fn load(c: &rusqlite::Connection, date: &str, today: &str) -> crate::core::error::AppResult<DayView> {
    Ok(build_day(&*crate::modules::workouts::repo::cache::load_cached(c)?, date, today))
}

pub fn build_day(data: &Dataset, date: &str, today: &str) -> DayView {
    let empty = DayLog::empty(date);
    let log = data.logs.get(date).unwrap_or(&empty);
    let program = effective_program(data, date);
    let day = workout_for_date(date, program);
    let statuses = pattern_statuses(data, date);
    let exercises: Vec<ExerciseView> =
        day.exercises.iter().map(|e| exercise_view(data, date, log, e, &statuses)).collect();
    let explicit = data.weights.iter().any(|w| w.date == date);
    let rest = day.exercises.is_empty();
    let mut view = DayView {
        date: date.to_string(),
        pretty: dates::pretty(date),
        day_id: day.id.clone(),
        title: day.title.clone(),
        tag: day.tag.clone(),
        rest,
        version_from: version_from_at(&data.versions, date),
        vacation: log.vacation,
        notes: log.notes.clone(),
        exercises,
        progress: workout_progress(log, &day),
        volume: session_volume(log, &day),
        meals: meal_views(data, log),
        totals: meal_totals(data, log),
        targets: diet_targets(&data.diets, date),
        extras: log.extras.clone(),
        habits: habit_views(data, log, !rest),
        bodyweight: BodyRef {
            kg: weight_on_date(data, date),
            since: weight_since_date(data, date),
            explicit,
        },
        training: training_profile(data, today),
        checklist: vec![],
        autofill: data.autofill,
        cardio_note: cardio_note(),
    };
    view.checklist = checklist(&view);
    view
}
