//! Program resolution: which split, day and name apply on a date.

use super::dates;
use crate::modules::workouts::model::{Dataset, DayLog, Exercise, ProgramVersion, WorkoutDay};
use crate::modules::workouts::names::muscle_by_id;

/// The split in effect on `date` — the latest version with from ≤ date, else the
/// first version (progress's `effectiveProgram`).
pub fn program_at<'a>(versions: &'a [ProgramVersion], date: &str) -> &'a [WorkoutDay] {
    let Some(first) = versions.first() else { return &[] };
    let mut chosen = &first.program;
    for v in versions {
        if v.from.as_str() <= date {
            chosen = &v.program;
        }
    }
    chosen
}

pub fn effective_program<'a>(data: &'a Dataset, date: &str) -> &'a [WorkoutDay] {
    program_at(&data.versions, date)
}

/// The version `from` key in effect on `date`.
pub fn version_from_at(versions: &[ProgramVersion], date: &str) -> Option<String> {
    let mut chosen = versions.first().map(|v| v.from.clone());
    for v in versions {
        if v.from.as_str() <= date {
            chosen = Some(v.from.clone());
        }
    }
    chosen
}

/// The scheduled workout for a date (no matching weekday → rest).
pub fn workout_for_date(date: &str, program: &[WorkoutDay]) -> WorkoutDay {
    let dow = dates::dow(date);
    program.iter().find(|w| w.dow == dow).cloned().unwrap_or_else(WorkoutDay::rest)
}

pub fn day_on(data: &Dataset, date: &str) -> WorkoutDay {
    workout_for_date(date, effective_program(data, date))
}

/// Effective swapped name for an exercise on a date, or "" if none. A per-day
/// swap wins; otherwise a persistent swap applies from its `from` date.
pub fn exercise_swap(data: &Dataset, date: &str, log: Option<&DayLog>, ex: &Exercise) -> String {
    if let Some(name) = log.and_then(|l| l.swaps.get(&ex.id)).filter(|s| !s.is_empty()) {
        return name.clone();
    }
    match data.swaps.get(&ex.id) {
        Some(p) if !p.name.is_empty() && date >= p.from.as_str() => p.name.clone(),
        _ => String::new(),
    }
}

/// Primary muscle: explicit tag, else the built-in default for the id, else "other".
pub fn muscle_of(ex: &Exercise) -> String {
    if let Some(m) = ex.muscle.as_ref().filter(|m| !m.is_empty()) {
        return m.clone();
    }
    muscle_by_id(&ex.id).unwrap_or("other").to_string()
}

/// "4×6–10" or "3×8" for fixed targets.
pub fn scheme(ex: &Exercise) -> String {
    if ex.rep_low == ex.rep_high {
        format!("{}×{}", ex.sets, ex.rep_high)
    } else {
        format!("{}×{}–{}", ex.sets, ex.rep_low, ex.rep_high)
    }
}
