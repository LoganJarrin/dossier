//! Question volume (with a dated log for the weekly chart and multi-level undo),
//! the error log and its pattern view, and Bluebook calibration. Their writes
//! are `cmd_edit::SatOp`.

use chrono::NaiveDate;
use rusqlite::Connection;
use serde::Serialize;
use tauri::State;

use super::content::{timeline, TimelineRow};
use super::domain::*;
use super::plan::sat::{self, Bump, Counts};
use super::stats::{self, DomainPattern, SpacingWarning, WeekVolume};
use super::vocab::{CAUSES, DOMAINS};
use super::{guards, store};
use crate::core::day;
use crate::core::error::AppResult;
use crate::core::AppState;

const CHART_WEEKS: i64 = 12;

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SatError {
    pub id: i64,
    pub day: String,
    pub domain: String,
    pub cause: String,
    pub note: String,
    pub resolved: bool,
}

#[derive(Serialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Bluebook {
    pub id: i64,
    pub day: String,
    pub rw: Option<i64>,
    pub math: Option<i64>,
    pub total: Option<i64>,
    pub notes: String,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SatView {
    pub counts: Counts,
    pub target: i64,
    pub progress: f64,
    pub math_share: Option<i64>,
    pub last_bump: Option<Bump>,
    pub weekly: Vec<WeekVolume>,
    pub pace_per_week: i64,
    pub errors: Vec<SatError>,
    pub error_count: i64,
    pub patterns: Vec<DomainPattern>,
    pub pattern_weeks: Option<i64>,
    pub bluebook: Vec<Bluebook>,
    pub spacing: Option<SpacingWarning>,
    pub calendar: Vec<TimelineRow>,
    pub domains: [&'static str; 8],
    pub causes: [&'static str; 4],
}

fn bluebook(c: &Connection) -> AppResult<Vec<Bluebook>> {
    store::rows(c, "SELECT id, day, rw, math, notes FROM study_bluebook_tests ORDER BY day DESC, id DESC", [], |r| {
        let (rw, math): (Option<i64>, Option<i64>) = (r.get(2)?, r.get(3)?);
        Ok(Bluebook { id: r.get(0)?, day: r.get(1)?, rw, math, total: rw.zip(math).map(|(a, b)| a + b), notes: r.get(4)? })
    })
}

pub fn sat_view(c: &Connection, today: NaiveDate, pattern_weeks: Option<i64>) -> AppResult<SatView> {
    let counts = sat::counts(c)?;
    let log = sat::bumps_since(c, day::shift(day::monday_of(today), -7 * (CHART_WEEKS - 1)))?;

    let errors = store::rows(
        c,
        "SELECT id, day, domain, cause, note, resolved FROM study_sat_errors ORDER BY day DESC, id DESC LIMIT ?1",
        [ERROR_LOG_ROWS as i64],
        |r| {
            Ok(SatError {
                id: r.get(0)?,
                day: r.get(1)?,
                domain: r.get(2)?,
                cause: r.get(3)?,
                note: r.get(4)?,
                resolved: r.get(5)?,
            })
        },
    )?;
    let error_count: i64 = c.query_row("SELECT COUNT(*) FROM study_sat_errors", [], |r| r.get(0))?;
    let pattern_weeks = pattern_weeks.filter(|w| [2, 4, 8].contains(w));
    let since = pattern_weeks.map(|w| day::fmt(stats::window_start(today, w))).unwrap_or_default();
    let pairs: Vec<(String, String)> = store::rows(
        c,
        "SELECT domain, cause FROM study_sat_errors WHERE day >= ?1 ORDER BY day, id",
        [&since],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let patterns = stats::aggregate_errors(pairs.iter().map(|(d, c)| (d.as_str(), c.as_str())));

    let bluebook = bluebook(c)?;
    let test_days: Vec<NaiveDate> = bluebook.iter().filter_map(|b| day::parse(&b.day)).collect();
    let plan = sat_plan();
    Ok(SatView {
        progress: stats::progress_fraction(counts.total as f64, plan.question_target as f64),
        math_share: (counts.total > 0).then(|| ((100.0 * counts.math as f64) / counts.total as f64).round() as i64),
        counts,
        target: plan.question_target,
        last_bump: sat::last_bump(c)?,
        weekly: stats::weekly_volume(&log, today, CHART_WEEKS),
        pace_per_week: plan.weekly_pace,
        errors,
        error_count,
        patterns,
        pattern_weeks,
        spacing: stats::bluebook_spacing_warning(&test_days, plan.bluebook_min_spacing_days),
        bluebook,
        calendar: timeline(c, "sat", Some(today))?,
        domains: DOMAINS,
        causes: CAUSES,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn study_sat(state: State<'_, AppState>, today: String, pattern_weeks: Option<i64>) -> AppResult<SatView> {
    let d = guards::day(&today, "today")?;
    state.db.call(move |c| sat_view(c, d, pattern_weeks)).await
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SatSummary {
    pub total: i64,
    pub target: i64,
    pub progress: f64,
    pub latest_bluebook: Option<Bluebook>,
}

#[tauri::command]
#[specta::specta]
pub async fn study_sat_summary(state: State<'_, AppState>) -> AppResult<SatSummary> {
    state
        .db
        .call(|c| {
            let total = sat::counts(c)?.total;
            let target = sat_plan().question_target;
            Ok(SatSummary {
                total,
                target,
                progress: stats::progress_fraction(total as f64, target as f64),
                latest_bluebook: bluebook(c)?.into_iter().next(),
            })
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::super::test_conn;
    use super::super::vocab::SatSection;
    use super::*;

    #[test]
    fn bumps_clamp_log_and_undo_in_order() {
        let mut c = test_conn();
        assert_eq!(sat::bump(&mut c, "2026-10-05", SatSection::Math, 40).unwrap(), 40);
        assert_eq!(sat::bump(&mut c, "2026-10-06", SatSection::Rw, 10).unwrap(), 10);
        assert_eq!(sat::bump(&mut c, "2026-10-06", SatSection::Rw, -50).unwrap(), -10, "clamped at zero");
        let v = sat_view(&c, day::parse("2026-10-06").unwrap(), None).unwrap();
        assert_eq!((v.counts.math, v.counts.rw), (40, 0));
        assert_eq!(v.weekly.last().unwrap().total, 40);
        let u = sat::undo(&mut c).unwrap().unwrap();
        assert_eq!((u.section, u.delta), (SatSection::Rw, -10));
        sat::undo(&mut c).unwrap();
        sat::undo(&mut c).unwrap();
        assert!(sat::undo(&mut c).unwrap().is_none());
        let v = sat_view(&c, day::parse("2026-10-06").unwrap(), None).unwrap();
        assert_eq!(v.counts.total, 0);
    }

    #[test]
    fn pattern_window_filters_old_misses() {
        let c = test_conn();
        c.execute(
            "INSERT INTO study_sat_errors(day, domain, cause) VALUES
             ('2026-10-05', 'Algebra', 'careless'), ('2026-08-01', 'Geo/Trig', 'concept gap')",
            [],
        )
        .unwrap();
        let today = day::parse("2026-10-06").unwrap();
        assert_eq!(sat_view(&c, today, None).unwrap().patterns.len(), 2);
        let v = sat_view(&c, today, Some(2)).unwrap();
        assert_eq!(v.patterns.len(), 1);
        assert_eq!(v.pattern_weeks, Some(2));
        assert_eq!(sat_view(&c, today, Some(3)).unwrap().pattern_weeks, None);
    }
}
