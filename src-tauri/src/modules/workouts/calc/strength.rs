//! Strength history, PRs and last-session lookups.

use serde::Serialize;

use super::body::weight_on_date;
use super::sets::{set_score, top_set};
use crate::modules::workouts::model::{Dataset, Exercise, LoadMode, SetEntry};

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExSession {
    pub date: String,
    pub weight: f64,
    pub reps: i64,
    /// e1RM (loaded) or best reps (pure bodyweight)
    pub score: f64,
}

/// Top set per logged date for an exercise, chronological.
pub fn exercise_history(data: &Dataset, ex: &Exercise) -> Vec<ExSession> {
    let mut out = Vec::new();
    for (date, log) in &data.logs {
        let Some(top) = top_set(Some(log), ex) else { continue };
        let bw = if ex.mode == LoadMode::BwPlus {
            weight_on_date(data, date).unwrap_or(0.0)
        } else {
            0.0
        };
        out.push(ExSession {
            date: date.clone(),
            weight: top.weight.unwrap_or(0.0),
            reps: top.reps.unwrap_or(0),
            score: set_score(ex, top, bw),
        });
    }
    out
}

/// Highest score; the earliest wins ties.
pub fn best_session(history: &[ExSession]) -> Option<&ExSession> {
    let mut best = history.first()?;
    for s in history {
        if s.score > best.score {
            best = s;
        }
    }
    Some(best)
}

/// Is the top set on `date` strictly better than every other logged date?
pub fn is_pr_in(history: &[ExSession], date: &str) -> bool {
    let Some(cur) = history.iter().find(|s| s.date == date) else { return false };
    let others: Vec<ExSession> = history.iter().filter(|s| s.date != date).cloned().collect();
    match best_session(&others) {
        Some(b) => cur.score > b.score,
        None => false,
    }
}

#[cfg(test)]
pub fn is_pr(data: &Dataset, ex: &Exercise, date: &str) -> bool {
    is_pr_in(&exercise_history(data, ex), date)
}

/// Most recent prior session with any reps entered, with its full set list.
pub fn last_session_sets<'a>(
    data: &'a Dataset,
    ex: &Exercise,
    before: &str,
) -> Option<(&'a str, &'a [SetEntry])> {
    for (date, log) in data.logs.range(..before.to_string()).rev() {
        if let Some(arr) = log.sets.get(&ex.id) {
            if arr.iter().any(|s| s.reps.is_some() && !s.skipped) {
                return Some((date.as_str(), arr.as_slice()));
            }
        }
    }
    None
}

/// Most recent prior date with a completed top set.
#[cfg(test)]
pub fn last_performance<'a>(
    data: &'a Dataset,
    ex: &Exercise,
    before: &str,
) -> Option<(&'a str, &'a SetEntry)> {
    for (date, log) in data.logs.range(..before.to_string()).rev() {
        if let Some(t) = top_set(Some(log), ex) {
            return Some((date.as_str(), t));
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPoint {
    pub date: String,
    pub weight: f64,
    pub reps: i64,
    pub score: f64,
    /// a new running best at this point (first session excluded)
    pub pr: bool,
}

/// History annotated with running-best PR markers for the e1RM chart.
pub fn history_with_prs(history: &[ExSession]) -> Vec<HistoryPoint> {
    let mut best: Option<f64> = None;
    history
        .iter()
        .map(|s| {
            let pr = matches!(best, Some(b) if s.score > b);
            best = Some(best.map_or(s.score, |b| b.max(s.score)));
            HistoryPoint { date: s.date.clone(), weight: s.weight, reps: s.reps, score: s.score, pr }
        })
        .collect()
}
