//! Small summaries of a day and a week for other modules (Home's brief and
//! Weekly Review), so they never load the dataset or run calc themselves.
//! Both return `None` while no program is set up.

use chrono::NaiveDate;
use rusqlite::Connection;
use serde::Serialize;

use crate::core::day::{fmt as day_key, WeekRange};
use crate::core::error::AppResult;
use crate::modules::workouts::calc::program::effective_program;
use crate::modules::workouts::calc::review::{consistency, week_sessions, weekly_volume, DayCell};
use crate::modules::workouts::calc::strength::{exercise_history, is_pr_in, ExSession};
use crate::modules::workouts::model::{Dataset, Exercise, HabitStatus, LoadMode};
use crate::modules::workouts::repo::cache::load_cached;
use crate::modules::workouts::view::day::build_day;

fn has_program(c: &Connection) -> AppResult<bool> {
    Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM workouts_program_version)", [], |r| r.get(0))?)
}

// ---------------------------------------------------------------- day

#[derive(Debug, Clone, PartialEq)]
pub struct HabitSummary {
    pub name: String,
    pub done: bool,
    pub skipped: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DaySummary {
    pub title: String,
    pub tag: String,
    pub rest: bool,
    pub vacation: bool,
    pub sets_done: i64,
    pub sets_total: i64,
    pub protein: f64,
    pub protein_target: f64,
    /// Habits that apply that day.
    pub habits: Vec<HabitSummary>,
}

/// `date`'s workout, sets, protein and habits.
pub fn day(c: &Connection, date: &str) -> AppResult<Option<DaySummary>> {
    if !has_program(c)? {
        return Ok(None);
    }
    let v = build_day(&*load_cached(c)?, date, date);
    let habits = v
        .habits
        .iter()
        .filter(|h| h.applies)
        .map(|h| HabitSummary {
            name: h.name.clone(),
            done: h.status == Some(HabitStatus::Done),
            skipped: h.status == Some(HabitStatus::Skipped),
        })
        .collect();
    Ok(Some(DaySummary {
        title: v.title,
        tag: v.tag,
        rest: v.rest,
        vacation: v.vacation,
        sets_done: v.progress.done,
        sets_total: v.progress.total,
        protein: v.totals.protein,
        protein_target: v.targets.protein,
        habits,
    }))
}

// ---------------------------------------------------------------- week

/// Lifts shown in the trend list.
pub const TOP_LIFTS: usize = 3;
/// Sessions plotted per lift.
pub const TREND_POINTS: usize = 8;

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PrHit {
    pub name: String,
    pub date: String,
    pub weight: f64,
    pub reps: i64,
    pub reps_only: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LiftTrend {
    pub key: String,
    pub name: String,
    /// Scores are best reps rather than e1RM (pure bodyweight).
    pub reps_only: bool,
    /// Top-set scores of the last sessions up to Sunday, oldest first.
    pub points: Vec<f64>,
    pub best_this_week: Option<f64>,
    pub best_before: Option<f64>,
}

/// Sessions done against the schedule, the week's consistency cells, PRs hit
/// and the trend of the most-trained lifts.
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TrainingWeek {
    pub done: i64,
    pub planned: i64,
    pub volume: f64,
    /// Monday through Sunday: trained | rest | missed | future | vacation | before.
    pub cells: Vec<DayCell>,
    pub prs: Vec<PrHit>,
    pub lifts: Vec<LiftTrend>,
}

/// Each exercise in the split effective on `date`, once.
fn week_exercises(data: &Dataset, date: &str) -> Vec<Exercise> {
    let mut out: Vec<Exercise> = Vec::new();
    for e in effective_program(data, date).iter().flat_map(|d| d.exercises.iter()) {
        if !out.iter().any(|x| x.id == e.id) {
            out.push(e.clone());
        }
    }
    out
}

fn best(sessions: impl Iterator<Item = f64>) -> Option<f64> {
    sessions.fold(None, |acc, s| Some(acc.map_or(s, |a: f64| a.max(s))))
}

/// PRs set inside `[monday, sunday]`, judged only against sessions up to Sunday.
pub fn prs_in_week(name: &str, reps_only: bool, upto: &[ExSession], monday: &str) -> Vec<PrHit> {
    upto.iter()
        .filter(|s| s.date.as_str() >= monday && is_pr_in(upto, &s.date))
        .map(|s| PrHit { name: name.to_string(), date: s.date.clone(), weight: s.weight, reps: s.reps, reps_only })
        .collect()
}

/// The trend of one lift from its sessions up to Sunday.
pub fn trend(ex: &Exercise, upto: &[ExSession], monday: &str) -> LiftTrend {
    let skip = upto.len().saturating_sub(TREND_POINTS);
    LiftTrend {
        key: ex.id.clone(),
        name: ex.name.clone(),
        reps_only: ex.mode == LoadMode::Bw,
        points: upto.iter().skip(skip).map(|s| s.score).collect(),
        best_this_week: best(upto.iter().filter(|s| s.date.as_str() >= monday).map(|s| s.score)),
        best_before: best(upto.iter().filter(|s| s.date.as_str() < monday).map(|s| s.score)),
    }
}

fn lifts_and_prs(data: &Dataset, monday: &str, sunday: &str) -> (Vec<LiftTrend>, Vec<PrHit>) {
    let mut ranked: Vec<(Exercise, Vec<ExSession>)> = week_exercises(data, sunday)
        .into_iter()
        .map(|e| {
            let mut upto: Vec<ExSession> =
                exercise_history(data, &e).into_iter().filter(|s| s.date.as_str() <= sunday).collect();
            upto.sort_by(|a, b| a.date.cmp(&b.date));
            (e, upto)
        })
        .filter(|(_, h)| !h.is_empty())
        .collect();
    let mut prs: Vec<PrHit> = ranked
        .iter()
        .flat_map(|(e, h)| prs_in_week(&e.name, e.mode == LoadMode::Bw, h, monday))
        .collect();
    prs.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.name.cmp(&b.name)));
    // Most-trained first; ties keep program order.
    ranked.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
    let lifts = ranked.iter().take(TOP_LIFTS).map(|(e, h)| trend(e, h, monday)).collect();
    (lifts, prs)
}

/// The week in `range`, counted up to `today`.
pub fn week(c: &Connection, range: &WeekRange, today: NaiveDate) -> AppResult<Option<TrainingWeek>> {
    if !has_program(c)? {
        return Ok(None);
    }
    let data = load_cached(c)?;
    let (monday, sunday) = (day_key(range.monday), day_key(range.sunday));
    // `week_sessions` counts the week holding its date, up to that date.
    let sessions = week_sessions(&data, &day_key(range.clamp(today)));
    let (lifts, prs) = lifts_and_prs(&data, &monday, &sunday);
    Ok(Some(TrainingWeek {
        done: if range.monday > today { 0 } else { sessions.done },
        planned: sessions.scheduled,
        volume: weekly_volume(&data, &sunday, 1).first().map_or(0.0, |v| v.volume),
        cells: consistency(&data, &monday, &sunday, &day_key(today)),
        prs,
        lifts,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(date: &str, score: f64) -> ExSession {
        ExSession { date: date.into(), weight: score, reps: 5, score }
    }

    fn ex() -> Exercise {
        Exercise {
            id: "mon-incline".into(),
            name: "Incline press".into(),
            sets: 3,
            rep_low: 6,
            rep_high: 10,
            mode: LoadMode::Weighted,
            muscle: None,
            pattern: None,
            note: None,
            variants: vec![],
        }
    }

    #[test]
    fn only_this_weeks_records_count() {
        let h = vec![s("2026-09-28", 100.0), s("2026-10-05", 110.0), s("2026-10-08", 105.0)];
        let prs = prs_in_week("Incline press", false, &h, "2026-10-05");
        assert_eq!(prs.len(), 1);
        assert_eq!(prs[0].date, "2026-10-05");
        assert!(prs_in_week("x", false, &h[..1], "2026-09-28").is_empty(), "a first session is not a PR");
    }

    #[test]
    fn trend_splits_before_and_this_week() {
        let mut h: Vec<ExSession> = (1..=9).map(|i| s(&format!("2026-09-{:02}", i), i as f64)).collect();
        h.push(s("2026-10-06", 20.0));
        let t = trend(&ex(), &h, "2026-10-05");
        assert_eq!(t.points.len(), TREND_POINTS);
        assert_eq!(t.points.last(), Some(&20.0));
        assert_eq!((t.best_this_week, t.best_before), (Some(20.0), Some(9.0)));
        let quiet = trend(&ex(), &h[..3], "2026-10-05");
        assert_eq!(quiet.best_this_week, None);
    }

    #[test]
    fn nothing_without_a_program() {
        crate::modules::test_db()
            .with(|c| {
                assert_eq!(day(c, "2026-10-07")?, None);
                let today = crate::core::day::parse("2026-10-07").unwrap();
                assert!(week(c, &WeekRange::containing(today), today)?.is_none());
                Ok(())
            })
            .unwrap();
    }
}
