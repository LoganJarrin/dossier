//! Fixtures for the calculator tests. Expected values are derived by hand from
//! progress's selectors (same inputs → same JS arithmetic).

mod body;
mod gain;
mod review;
mod rotation;
mod sets;
mod strength;

use crate::modules::workouts::model::{
    Dataset, DayLog, Exercise, LoadMode, ProgramVersion, SetEntry, TrainingProfile, WeightEntry, WorkoutDay,
};
use crate::modules::workouts::seed::{config, diet::diet_versions, pattern_pools};

pub fn ex(id: &str, sets: i64, lo: i64, hi: i64, mode: LoadMode) -> Exercise {
    Exercise {
        id: id.into(),
        name: id.into(),
        sets,
        rep_low: lo,
        rep_high: hi,
        mode,
        muscle: None,
        pattern: None,
        note: None,
        variants: vec![],
    }
}

pub fn named(mut e: Exercise, name: &str) -> Exercise {
    e.name = name.into();
    e
}

pub fn s(w: f64, r: i64) -> SetEntry {
    SetEntry { weight: Some(w), reps: Some(r), skipped: false }
}

pub fn reps(r: i64) -> SetEntry {
    SetEntry { weight: None, reps: Some(r), skipped: false }
}

pub fn log(date: &str, sets: &[(&str, Vec<SetEntry>)]) -> DayLog {
    let mut l = DayLog::empty(date);
    for (k, v) in sets {
        l.sets.insert(k.to_string(), v.clone());
    }
    l
}

pub fn wd(id: &str, dow: u32, exercises: Vec<Exercise>) -> WorkoutDay {
    WorkoutDay { id: id.into(), dow, title: format!("{id} day"), tag: String::new(), exercises }
}

pub fn dataset(program: Vec<WorkoutDay>) -> Dataset {
    Dataset {
        versions: vec![ProgramVersion { from: "2000-01-01".into(), program }],
        diets: diet_versions(config()),
        pools: pattern_pools(config()),
        ..Default::default()
    }
}

pub fn with_logs(mut d: Dataset, logs: Vec<DayLog>) -> Dataset {
    for l in logs {
        d.logs.insert(l.date.clone(), l);
    }
    d
}

pub fn with_weights(mut d: Dataset, ws: &[(&str, f64)]) -> Dataset {
    d.weights = ws.iter().map(|(date, kg)| WeightEntry { date: date.to_string(), kg: *kg }).collect();
    d
}

pub fn with_profile(mut d: Dataset, since: &str, target: f64) -> Dataset {
    d.profile = Some(TrainingProfile { since: since.into(), target_weekly_gain: target });
    d
}

pub fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} != {b}");
}
