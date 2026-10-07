//! Set-level formulas: e1RM, completion, scores, verdicts, volume.

use serde::Serialize;

use super::{js_round, to_fixed};
use crate::modules::workouts::model::{DayLog, Exercise, LoadMode, SetEntry, WorkoutDay};

/// Estimated 1RM — the rounded average of Epley and Brzycki.
pub fn estimate_1rm(weight: f64, reps: f64) -> f64 {
    if weight <= 0.0 || reps <= 0.0 {
        return 0.0;
    }
    if reps == 1.0 {
        return js_round(weight);
    }
    let epley = weight * (1.0 + reps / 30.0);
    let brzycki = if reps < 37.0 { weight * (36.0 / (37.0 - reps)) } else { epley };
    js_round((epley + brzycki) / 2.0)
}

fn w(s: &SetEntry) -> f64 {
    s.weight.unwrap_or(0.0)
}
fn r(s: &SetEntry) -> f64 {
    s.reps.unwrap_or(0) as f64
}

/// Comparable strength score: e1RM for loaded work, reps for pure bodyweight;
/// bodyweight + added uses `bw + added` as the load (reps when no load is known).
pub fn set_score(ex: &Exercise, s: &SetEntry, bw: f64) -> f64 {
    match ex.mode {
        LoadMode::Bw => r(s),
        LoadMode::Weighted => estimate_1rm(w(s), r(s)),
        LoadMode::BwPlus => {
            let load = bw + w(s);
            if load > 0.0 {
                estimate_1rm(load, r(s))
            } else {
                r(s)
            }
        }
    }
}

/// Done when reps are filled (+ weight unless bodyweight); skipped never counts.
pub fn set_complete(ex: &Exercise, s: &SetEntry) -> bool {
    if s.skipped {
        return false;
    }
    let reps = s.reps.is_some();
    if ex.mode.is_bodyweight() {
        reps
    } else {
        reps && s.weight.is_some()
    }
}

pub fn sets_done(log: &DayLog, ex: &Exercise) -> i64 {
    log.sets_of(&ex.id).iter().filter(|s| set_complete(ex, s)).count() as i64
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, specta::Type)]
pub struct WorkoutProgress {
    pub done: i64,
    pub total: i64,
    pub skipped: i64,
}

/// Logged sets vs prescribed — skipped exercises are excluded.
pub fn workout_progress(log: &DayLog, day: &WorkoutDay) -> WorkoutProgress {
    let mut p = WorkoutProgress::default();
    for e in &day.exercises {
        if log.skipped.contains(&e.id) {
            p.skipped += 1;
            continue;
        }
        p.total += e.sets;
        p.done += sets_done(log, e);
    }
    p
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Verdict {
    /// empty | partial | advance | hold | reduce
    pub kind: &'static str,
    pub label: String,
    pub reason: String,
}

fn verdict(kind: &'static str, label: &str, reason: String) -> Verdict {
    Verdict { kind, label: label.to_string(), reason }
}

/// Double-progression verdict from the average reps over all working sets.
pub fn progression(log: &DayLog, ex: &Exercise) -> Verdict {
    let done: Vec<&SetEntry> = log.sets_of(&ex.id).iter().filter(|s| set_complete(ex, s)).collect();
    if done.is_empty() {
        return verdict("empty", "", String::new());
    }
    if (done.len() as i64) < ex.sets {
        let reason = format!("{}/{} sets — log them all for a read.", done.len(), ex.sets);
        return verdict("partial", "", reason);
    }
    let reps: Vec<f64> = done.iter().map(|s| r(s)).collect();
    let avg = reps.iter().sum::<f64>() / reps.len() as f64;
    let a = if avg.fract() == 0.0 { format!("{}", avg as i64) } else { to_fixed(avg, 1) };
    let fixed = ex.rep_low == ex.rep_high;
    let bw = ex.mode == LoadMode::Bw;
    let (lo, hi) = (ex.rep_low, ex.rep_high);
    let advance_at = (if bw && fixed { hi + 1 } else { hi }) as f64;
    let reduce_below = (if fixed { hi - 1 } else { lo }) as f64;

    if avg >= advance_at {
        let reason = if bw {
            format!("avg {a} reps — clearing {hi}. add reps or a harder variation.")
        } else if fixed {
            format!("avg {a} reps — hit {hi} across all sets. add weight next session.")
        } else {
            format!("avg {a} reps — topped the {lo}–{hi} range. add weight next session.")
        };
        return verdict("advance", if bw { "add reps ↑" } else { "add weight ↑" }, reason);
    }
    if avg < reduce_below {
        let reason = if bw {
            format!("avg {a} reps — short of {hi}. keep building toward it.")
        } else if fixed {
            format!("avg {a} reps — a couple short of {hi}. ease the weight a touch.")
        } else {
            format!("avg {a} reps — under the {lo} floor. weight's too high, drop it a little.")
        };
        return verdict("reduce", if bw { "build up" } else { "drop weight" }, reason);
    }
    let reason = if fixed {
        format!("avg {a} reps — on the {hi} target. hold and keep them clean.")
    } else {
        format!("avg {a} reps — in range. hold the weight and climb toward {hi}.")
    };
    verdict("hold", if fixed { "on target" } else { "in range" }, reason)
}

/// Best completed set of the day by score (first wins ties).
pub fn top_set<'a>(log: Option<&'a DayLog>, ex: &Exercise) -> Option<&'a SetEntry> {
    let log = log?;
    let mut best: Option<&SetEntry> = None;
    let mut best_score = -1.0;
    for s in log.sets_of(&ex.id) {
        if !set_complete(ex, s) {
            continue;
        }
        let score = set_score(ex, s, 0.0);
        if score > best_score {
            best_score = score;
            best = Some(s);
        }
    }
    best
}

/// External tonnage (kg) over filled sets; pure bodyweight adds none.
pub fn session_volume(log: &DayLog, day: &WorkoutDay) -> f64 {
    let mut v = 0.0;
    for e in &day.exercises {
        if e.mode == LoadMode::Bw {
            continue;
        }
        for s in log.sets_of(&e.id) {
            if let (Some(wt), Some(rp)) = (s.weight, s.reps) {
                v += wt * rp as f64;
            }
        }
    }
    js_round(v)
}

/// Did the day have any completed set on a scheduled exercise?
pub fn trained(log: &DayLog, day: &WorkoutDay) -> bool {
    day.exercises.iter().any(|e| sets_done(log, e) > 0)
}
