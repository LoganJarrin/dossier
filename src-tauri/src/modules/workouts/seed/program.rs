//! The training program from the personal config (`[[workouts.program_versions]]`
//! and `[[workouts.aliases]]`), converted to the module's model.

use crate::core::personal::{self, Alias, Workouts};
use crate::modules::workouts::model::{Exercise, LoadMode, ProgramVersion, WorkoutDay};
use crate::modules::workouts::names::norm_name;

/// The date a progress backup's legacy single `program` applies from.
pub const EPOCH: &str = "2000-01-01";

fn exercise(e: &personal::Exercise) -> Exercise {
    Exercise {
        id: e.id.clone(),
        name: e.name.clone(),
        sets: e.sets,
        rep_low: e.rep_low,
        rep_high: e.rep_high,
        mode: LoadMode::parse(&e.mode).unwrap_or(LoadMode::Weighted),
        muscle: e.muscle.clone(),
        pattern: e.pattern.clone(),
        note: e.note.clone(),
        variants: e.variants.clone(),
    }
}

/// One configured version's days.
pub fn days(v: &personal::ProgramVersion) -> Vec<WorkoutDay> {
    v.days
        .iter()
        .map(|d| WorkoutDay {
            id: d.id.clone(),
            dow: d.dow,
            title: d.title.clone(),
            tag: d.tag.clone(),
            exercises: d.exercises.iter().map(exercise).collect(),
        })
        .collect()
}

/// Every configured version, oldest first.
pub fn versions(w: &Workouts) -> Vec<ProgramVersion> {
    w.program_versions.iter().map(|v| ProgramVersion { from: v.from.clone(), program: days(v) }).collect()
}

/// The first configured split (empty without one).
pub fn first_program(w: &Workouts) -> Vec<WorkoutDay> {
    w.program_versions.first().map(days).unwrap_or_default()
}

/// The latest configured split (empty without one).
pub fn latest_program(w: &Workouts) -> Vec<WorkoutDay> {
    w.program_versions.last().map(days).unwrap_or_default()
}

/// Names a lift may be matched by when carrying ids across versions: its own,
/// plus the old names of an alias it is the new name of.
pub fn alias_candidates(aliases: &[Alias], name: &str) -> Vec<String> {
    let mut c = vec![norm_name(name)];
    for a in aliases {
        if norm_name(&a.name) == c[0] {
            c.extend(a.old_names.iter().cloned());
        }
    }
    c
}
