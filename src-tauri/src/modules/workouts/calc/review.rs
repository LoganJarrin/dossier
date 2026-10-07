//! Weekly review, consistency calendar, streaks and session counts.

use serde::Serialize;

use super::body::weight_on_date;
use super::dates;
use super::diet::{ate, meal_totals};
use super::gain::training_profile;
use super::program::{day_on, muscle_of};
use super::sets::{session_volume, sets_done, trained};
use super::{js_round, round_to};
use crate::modules::workouts::model::{Dataset, DayLog, HabitStatus, MealState, WorkoutDay};

/// Consecutive days a habit was done ending at `end`; an unticked `end` doesn't
/// break the count (progress `creatineStreak`).
pub fn habit_streak(data: &Dataset, habit_id: &str, end: &str) -> i64 {
    let done = |d: &str| {
        data.logs.get(d).and_then(|l| l.habits.get(habit_id)) == Some(&HabitStatus::Done)
    };
    let mut cursor = end.to_string();
    if !done(&cursor) {
        cursor = dates::add_days(end, -1);
    }
    let mut streak = 0;
    while done(&cursor) && streak < 5000 {
        streak += 1;
        cursor = dates::add_days(&cursor, -1);
    }
    streak
}

/// Days trained (a completed set on a scheduled exercise), as everywhere else.
pub fn sessions_logged(data: &Dataset) -> i64 {
    data.logs.values().filter(|log| trained(log, &day_on(data, &log.date))).count() as i64
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct MuscleSets {
    pub muscle: String,
    pub sets: i64,
}

/// Completed sets per muscle over the 7 days ending at `end`, most first.
pub fn weekly_muscle_sets(data: &Dataset, end: &str) -> Vec<MuscleSets> {
    let mut tally: Vec<MuscleSets> = Vec::new();
    for i in (0..=6).rev() {
        let d = dates::add_days(end, -i);
        let Some(log) = data.logs.get(&d) else { continue };
        for e in &day_on(data, &d).exercises {
            let n = sets_done(log, e);
            if n == 0 {
                continue;
            }
            let m = muscle_of(e);
            match tally.iter_mut().find(|t| t.muscle == m) {
                Some(t) => t.sets += n,
                None => tally.push(MuscleSets { muscle: m, sets: n }),
            }
        }
    }
    tally.sort_by(|a, b| b.sets.cmp(&a.sets));
    tally
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
#[serde(rename = "TrainingWeekSummary")]
#[serde(rename_all = "camelCase")]
pub struct WeekSummary {
    pub sessions: i64,
    pub volume: f64,
    pub avg_protein: f64,
    pub weight_change: Option<f64>,
    pub scheduled: i64,
}

/// Whether a day is excused: marked vacation and nothing trained. A session
/// logged on a vacation day still counts everywhere, like any other.
pub fn excused(log: Option<&DayLog>, day: &WorkoutDay) -> bool {
    log.is_some_and(|l| l.vacation && !trained(l, day))
}

/// Rolling 7-day summary ending at `end` (inclusive).
pub fn week_summary(data: &Dataset, end: &str) -> WeekSummary {
    let mut w = WeekSummary::default();
    let (mut protein_sum, mut protein_days) = (0.0, 0.0);
    for i in (0..=6).rev() {
        let d = dates::add_days(end, -i);
        let log = data.logs.get(&d);
        let day = day_on(data, &d);
        if excused(log, &day) {
            continue;
        }
        if !day.exercises.is_empty() {
            w.scheduled += 1;
            if let Some(l) = log.filter(|l| trained(l, &day)) {
                w.sessions += 1;
                w.volume += session_volume(l, &day);
            }
        }
        if let Some(l) = log {
            let t = meal_totals(data, l);
            if ate(&t) {
                protein_sum += t.protein;
                protein_days += 1.0;
            }
        }
    }
    w.avg_protein = if protein_days > 0.0 { js_round(protein_sum / protein_days) } else { 0.0 };
    let start = weight_on_date(data, &dates::add_days(end, -6));
    let stop = weight_on_date(data, end);
    w.weight_change = match (start, stop) {
        (Some(a), Some(b)) => Some(round_to(b - a, 1)),
        _ => None,
    };
    w
}

/// How one calendar day went against the training schedule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum DayState {
    Trained,
    Rest,
    Missed,
    Future,
    Vacation,
    /// Earlier than "training since".
    Before,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct DayCell {
    pub date: String,
    pub state: DayState,
}

pub fn day_state(data: &Dataset, d: &str, today: &str, since: &str) -> DayState {
    let log = data.logs.get(d);
    let day = day_on(data, d);
    if d < since {
        DayState::Before
    } else if excused(log, &day) {
        DayState::Vacation
    } else if d > today {
        DayState::Future
    } else if day.exercises.is_empty() {
        DayState::Rest
    } else if log.is_some_and(|l| trained(l, &day)) {
        DayState::Trained
    } else {
        DayState::Missed
    }
}

/// Per-day training state across an inclusive window (capped at 800 days);
/// days before "training since" are `before`, never missed.
pub fn consistency(data: &Dataset, from: &str, to: &str, today: &str) -> Vec<DayCell> {
    let since = training_profile(data, today).since;
    dates::range(from, to, 800)
        .into_iter()
        .map(|d| {
            let state = day_state(data, &d, today, &since);
            DayCell { date: d, state }
        })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct WeekSessions {
    /// sessions trained so far this Monday-start week
    pub done: i64,
    /// lifting days scheduled across the whole week (vacation excused)
    pub scheduled: i64,
}

/// This calendar week's sessions vs its schedule (Home widget).
pub fn week_sessions(data: &Dataset, today: &str) -> WeekSessions {
    let start = dates::week_start(today);
    let mut w = WeekSessions::default();
    for d in dates::range(&start, &dates::add_days(&start, 6), 7) {
        let log = data.logs.get(&d);
        let day = day_on(data, &d);
        if day.exercises.is_empty() || excused(log, &day) {
            continue;
        }
        w.scheduled += 1;
        if d.as_str() <= today && log.is_some_and(|l| trained(l, &day)) {
            w.done += 1;
        }
    }
    w
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(rename = "TrainingWeekVolume")]
#[serde(rename_all = "camelCase")]
pub struct WeekVolume {
    /// Monday of the week
    pub week: String,
    pub volume: f64,
    pub sessions: i64,
}

/// Tonnage per Monday-start week for the `weeks` weeks ending with `end`'s week.
pub fn weekly_volume(data: &Dataset, end: &str, weeks: i64) -> Vec<WeekVolume> {
    let last = dates::week_start(end);
    (0..weeks)
        .rev()
        .map(|i| {
            let wk = dates::add_days(&last, -7 * i);
            let mut v = WeekVolume { week: wk.clone(), volume: 0.0, sessions: 0 };
            for d in dates::range(&wk, &dates::add_days(&wk, 6), 7) {
                let Some(log) = data.logs.get(&d) else { continue };
                let day = day_on(data, &d);
                if trained(log, &day) {
                    v.sessions += 1;
                    v.volume += session_volume(log, &day);
                }
            }
            v
        })
        .collect()
}

/// A date shows in History when something was logged (progress `hasActivity`).
pub fn has_activity(data: &Dataset, date: &str) -> bool {
    let Some(log) = data.logs.get(date) else { return false };
    let day = day_on(data, date);
    let lifted = trained(log, &day);
    let ate_any = log.meals.values().any(|m| !matches!(m, MealState::Skipped));
    let habit = log.habits.values().any(|s| *s == HabitStatus::Done);
    lifted || ate_any || habit
}
