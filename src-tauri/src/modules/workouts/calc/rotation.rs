//! Lifecycle rotation engine (progress `patternStatuses`): bucket each pattern's
//! sessions by Monday-start week, detect earned jumps and two-week stalls.

use std::collections::BTreeMap;

use serde::Serialize;

use super::dates;
use super::fmt_kg;
use super::program::{day_on, effective_program};
use super::sets::set_complete;
use crate::modules::workouts::model::{Dataset, Exercise, LoadMode, PatternPool, SetEntry, WorkoutDay};
use crate::modules::workouts::names::norm_name;

pub fn pool_index_of_name(pool: &[String], name: &str) -> Option<usize> {
    let n = norm_name(name);
    pool.iter().position(|p| norm_name(p) == n)
}

pub fn pool_by_id<'a>(pools: &'a [PatternPool], id: &str) -> Option<&'a PatternPool> {
    pools.iter().find(|p| p.id == id)
}

pub fn pattern_for_name<'a>(pools: &'a [PatternPool], name: &str) -> Option<&'a PatternPool> {
    pools.iter().find(|p| pool_index_of_name(&p.pool, name).is_some())
}

/// Explicit pattern tag first, else matched by name against the pools.
pub fn pattern_id_of(pools: &[PatternPool], ex: &Exercise) -> Option<String> {
    if let Some(p) = &ex.pattern {
        return Some(p.clone());
    }
    pattern_for_name(pools, &ex.name).map(|p| p.id.clone())
}

/// What the rotation engine recommends for a pattern's current lift.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Reco {
    Add,
    Hold,
    Rotate,
    Calibrate,
    Exhausted,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PatternStatus {
    pub id: String,
    pub label: String,
    pub active: String,
    /// -1 when the active lift isn't in the pool
    pub pool_index: i64,
    pub next: Option<String>,
    pub pinned: bool,
    pub step: f64,
    pub mode: LoadMode,
    pub working_weight: Option<f64>,
    pub weeks: i64,
    pub stall_weeks: i64,
    pub earned_increase: bool,
    pub reco: Reco,
    pub detail: String,
    pub day_ids: Vec<String>,
    /// Lift the latest rotation came from, so it can be undone. Filled by the
    /// command layer from the rotation log; None here.
    pub undo_to: Option<String>,
}

#[derive(Clone, Copy, Debug)]
struct Rec {
    weight: f64,
    best_reps: f64,
    cleared: bool,
}

#[derive(Clone, Copy, Debug)]
struct WeekAgg {
    weight: f64,
    best_reps: f64,
    cleared: bool,
    sessions: usize,
}

fn pattern_session(sets: &[SetEntry], ex: &Exercise) -> Option<Rec> {
    let done: Vec<&SetEntry> = sets.iter().filter(|s| set_complete(ex, s)).collect();
    if done.is_empty() {
        return None;
    }
    let reps = |s: &SetEntry| s.reps.unwrap_or(0) as f64;
    let best_reps = done.iter().map(|s| reps(s)).fold(f64::MIN, f64::max);
    let weight = if ex.mode == LoadMode::Bw {
        0.0
    } else {
        done.iter().map(|s| s.weight.unwrap_or(0.0)).fold(f64::MIN, f64::max)
    };
    let cleared =
        done.len() as i64 >= ex.sets && done.iter().all(|s| reps(s) >= ex.rep_high as f64);
    Some(Rec { weight, best_reps, cleared })
}

/// Weekly results of the pattern's current lift only. Weeks of the lift it
/// rotated away from don't count, so a fresh rotation starts by calibrating
/// instead of inheriting the old lift's stall and weights.
fn weeklies(data: &Dataset, end: &str, pool: &PatternPool, active: &str) -> Vec<WeekAgg> {
    let active = norm_name(active);
    let mut by_week: BTreeMap<String, Vec<Rec>> = BTreeMap::new();
    for (date, log) in &data.logs {
        // Vacation sessions (a hotel gym, lighter loads) never read as a stall.
        if date.as_str() > end || log.vacation {
            continue;
        }
        let day = day_on(data, date);
        let Some(ex) =
            day.exercises.iter().find(|e| pattern_id_of(&data.pools, e).as_deref() == Some(pool.id.as_str()))
        else {
            continue;
        };
        if norm_name(&ex.name) != active {
            continue;
        }
        if let Some(rec) = pattern_session(log.sets_of(&ex.id), ex) {
            by_week.entry(dates::week_start(date)).or_default().push(rec);
        }
    }
    by_week
        .values()
        .map(|recs| WeekAgg {
            weight: recs.iter().map(|r| r.weight).fold(f64::MIN, f64::max),
            best_reps: recs.iter().map(|r| r.best_reps).fold(f64::MIN, f64::max),
            cleared: !recs.is_empty() && recs.iter().all(|r| r.cleared),
            sessions: recs.len(),
        })
        .collect()
}

fn compute(
    data: &Dataset,
    end: &str,
    pool: &PatternPool,
    active: &str,
    mode: LoadMode,
    day_ids: Vec<String>,
) -> PatternStatus {
    let w = weeklies(data, end, pool, active);
    let n = w.len();
    let last = w.last().copied();
    let working_weight = last.map(|l| l.weight);
    let earned = last.is_some_and(|l| l.cleared);

    let mut stall = 0;
    for i in (1..n).rev() {
        let (cur, prev) = (w[i], w[i - 1]);
        if cur.cleared || cur.weight > prev.weight || cur.best_reps > prev.best_reps {
            break;
        }
        stall += 1;
    }

    let idx = pool_index_of_name(&pool.pool, active);
    let next = if pool.pinned { None } else { idx.and_then(|i| pool.pool.get(i + 1).cloned()) };
    let step = fmt_kg(pool.step);

    let (reco, detail) = if n < 2 {
        let d = if n == 0 {
            "no logged weeks yet — first sessions calibrate the working weight."
        } else {
            "building a baseline — log one more week to read progress."
        };
        (Reco::Calibrate, d.to_string())
    } else if !pool.pinned && stall >= 2 && next.is_some() {
        let nx = next.as_deref().unwrap_or_default();
        (Reco::Rotate, format!("stalled {stall} weeks — rotate to {nx}, starting ~10% lighter to calibrate."))
    } else if !pool.pinned && stall >= 2 {
        let first = pool.pool.first().map(String::as_str).unwrap_or_default();
        (Reco::Exhausted, format!("stalled {stall} weeks — pool exhausted; deload or cycle back to {first}."))
    } else if earned {
        let target = match working_weight {
            Some(ww) if ww > 0.0 => format!(" (→ {})", fmt_kg(ww + pool.step)),
            _ => String::new(),
        };
        let both = if last.is_some_and(|l| l.sessions >= 2) { " both days" } else { "" };
        (Reco::Add, format!("cleared the top{both} — add {step} next week{target}."))
    } else if stall == 1 {
        (Reco::Hold, "one flat week — one more with no move and it rotates.".to_string())
    } else {
        (
            Reco::Hold,
            format!("holding — clear the top of the range on all sets, both days, to earn +{step}."),
        )
    };

    PatternStatus {
        id: pool.id.clone(),
        label: pool.label.clone(),
        active: active.to_string(),
        pool_index: idx.map_or(-1, |i| i as i64),
        next,
        pinned: pool.pinned,
        step: pool.step,
        mode,
        working_weight,
        weeks: n as i64,
        stall_weeks: stall,
        earned_increase: earned,
        reco,
        detail,
        day_ids,
        undo_to: None,
    }
}

/// Status for every rotating pattern present in the split effective on `end`,
/// ordered like the pool list.
pub fn pattern_statuses(data: &Dataset, end: &str) -> Vec<PatternStatus> {
    let mut seen: Vec<(String, String, LoadMode, Vec<String>)> = Vec::new();
    for day in effective_program(data, end) {
        for ex in &day.exercises {
            let Some(pid) = pattern_id_of(&data.pools, ex) else { continue };
            if pool_by_id(&data.pools, &pid).is_none() {
                continue;
            }
            match seen.iter_mut().find(|s| s.0 == pid) {
                Some(s) => {
                    if !s.3.contains(&day.id) {
                        s.3.push(day.id.clone());
                    }
                }
                None => seen.push((pid, ex.name.clone(), ex.mode, vec![day.id.clone()])),
            }
        }
    }
    let mut out: Vec<PatternStatus> = seen
        .into_iter()
        .filter_map(|(pid, active, mode, days)| {
            pool_by_id(&data.pools, &pid).map(|p| compute(data, end, p, &active, mode, days))
        })
        .collect();
    let order = |id: &str| data.pools.iter().position(|p| p.id == id).unwrap_or(usize::MAX);
    out.sort_by_key(|s| order(&s.id));
    out
}

/// The rename a rotation would apply on `today`: (current name, next name).
pub fn rotation_target(data: &Dataset, pattern_id: &str, today: &str) -> Option<(String, String)> {
    let pool = pool_by_id(&data.pools, pattern_id)?;
    if pool.pinned {
        return None;
    }
    let cur = effective_program(data, today)
        .iter()
        .find_map(|d| d.exercises.iter().find(|e| belongs(pool, e)))
        .map(|e| e.name.clone())
        .unwrap_or_default();
    let idx = pool_index_of_name(&pool.pool, &cur)?;
    let next = pool.pool.get(idx + 1)?.clone();
    Some((cur, next))
}

/// Exercise belongs to a pattern by tag or by pool name (progress ROTATE_PATTERN).
pub fn belongs(pool: &PatternPool, e: &Exercise) -> bool {
    e.pattern.as_deref() == Some(pool.id.as_str()) || pool_index_of_name(&pool.pool, &e.name).is_some()
}

/// Rename every exercise of `pool` to `to` and tag it with the pattern. With
/// `only_from`, only exercises currently named that (by normalized name) change,
/// so an undo never clobbers a lift the owner swapped by hand.
pub fn rename_pattern(
    program: Vec<WorkoutDay>,
    pool: &PatternPool,
    only_from: Option<&str>,
    to: &str,
) -> Vec<WorkoutDay> {
    let wanted = only_from.map(norm_name);
    program
        .into_iter()
        .map(|d| WorkoutDay {
            exercises: d
                .exercises
                .into_iter()
                .map(|e| {
                    let hit = belongs(pool, &e) && wanted.as_ref().is_none_or(|w| norm_name(&e.name) == *w);
                    if hit {
                        Exercise { name: to.to_string(), pattern: Some(pool.id.clone()), ..e }
                    } else {
                        e
                    }
                })
                .collect(),
            ..d
        })
        .collect()
}
