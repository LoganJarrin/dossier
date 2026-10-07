//! History continuity across program versions. When a later version introduces
//! a brand-new exercise id whose name (or a configured alias) matches a lift
//! the previous version had on the same day under an id that has disappeared,
//! the new id is folded back onto the old one — in the version and in the logs
//! dated within that version — so e1RM history and PRs stay continuous.

use std::collections::HashSet;

use crate::modules::workouts::names::norm_name;
use crate::modules::workouts::model::DayLog;
use crate::modules::workouts::seed::{self, program::alias_candidates};

use super::parse::Imported;

struct Remap {
    from_key: String,
    to_key: String,
    start: String,
}

fn plan(imp: &Imported) -> Vec<Remap> {
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for (i, v) in imp.versions.iter().enumerate() {
        if i == 0 {
            seen.extend(v.program.iter().flat_map(|d| d.exercises.iter().map(|e| e.id.clone())));
            continue;
        }
        let prev = &imp.versions[i - 1];
        for day in &v.program {
            let Some(pday) = prev.program.iter().find(|d| d.id == day.id) else { continue };
            let current: HashSet<&str> = day.exercises.iter().map(|e| e.id.as_str()).collect();
            let mut taken: HashSet<String> = HashSet::new();
            for e in &day.exercises {
                if seen.contains(&e.id) {
                    continue;
                }
                let cands = alias_candidates(&seed::config().aliases, &e.name);
                let hit = pday.exercises.iter().find(|p| {
                    !current.contains(p.id.as_str())
                        && !taken.contains(&p.id)
                        && cands.contains(&norm_name(&p.name))
                });
                if let Some(p) = hit {
                    taken.insert(p.id.clone());
                    out.push(Remap {
                        from_key: e.id.clone(),
                        to_key: p.id.clone(),
                        start: v.from.clone(),
                    });
                }
            }
        }
        seen.extend(v.program.iter().flat_map(|d| d.exercises.iter().map(|e| e.id.clone())));
    }
    out
}

fn rekey<T>(m: &mut std::collections::HashMap<String, T>, from: &str, to: &str) {
    if !m.contains_key(to) {
        if let Some(v) = m.remove(from) {
            m.insert(to.to_string(), v);
        }
    }
}

fn remap_log(log: &mut DayLog, from: &str, to: &str) -> bool {
    if log.sets.contains_key(to) {
        return false;
    }
    rekey(&mut log.sets, from, to);
    rekey(&mut log.ex_notes, from, to);
    rekey(&mut log.variant, from, to);
    rekey(&mut log.swaps, from, to);
    if log.skipped.remove(from) {
        log.skipped.insert(to.to_string());
    }
    true
}

/// Apply the remaps in place. Returns the number of exercises folded.
pub fn fold_aliases(imp: &mut Imported) -> usize {
    let remaps = plan(imp);
    for r in &remaps {
        // From the version that introduced the new id onward, wherever the old
        // id isn't already in use (later versions often clone the earlier one).
        for v in imp.versions.iter_mut().filter(|v| v.from >= r.start) {
            for day in v.program.iter_mut() {
                if day.exercises.iter().any(|e| e.id == r.to_key) {
                    continue;
                }
                for e in day.exercises.iter_mut().filter(|e| e.id == r.from_key) {
                    e.id = r.to_key.clone();
                }
            }
        }
        let mut conflicts = 0;
        for (date, log) in imp.logs.iter_mut() {
            let touches = log.sets.contains_key(&r.from_key) || log.skipped.contains(&r.from_key);
            if date.as_str() >= r.start.as_str() && touches && !remap_log(log, &r.from_key, &r.to_key) {
                conflicts += 1;
            }
        }
        let note = if conflicts > 0 { format!(" ({conflicts} day(s) kept separate)") } else { String::new() };
        let msg = format!(
            "Linked exercise id {} to {} from {} for continuous history{note}.",
            r.from_key, r.to_key, r.start
        );
        imp.warnings.push(msg);
    }
    remaps.len()
}
