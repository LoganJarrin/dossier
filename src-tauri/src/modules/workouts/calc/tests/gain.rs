use super::*;
use crate::modules::workouts::calc::gain::*;
use crate::modules::workouts::model::LoadMode::Weighted;

fn program() -> Vec<WorkoutDay> {
    vec![
        wd("mon", 1, vec![ex("mon-a", 3, 8, 12, Weighted)]),
        wd("wed", 3, vec![ex("wed-b", 2, 8, 12, Weighted)]),
    ]
}

/// Training since Mon 2026-09-28, today Sun 2026-10-04: Monday fully trained,
/// Wednesday missed, no food or weights logged.
fn scenario() -> Dataset {
    let mon = log("2026-09-28", &[("mon-a", vec![s(100.0, 10), s(100.0, 10), s(100.0, 10)])]);
    with_profile(with_logs(dataset(program()), vec![mon]), "2026-09-28", 0.35)
}

#[test]
fn adjusted_gain_formula() {
    // the 8-week window is clamped to "training since": 7 days covered
    let g = adjusted_gain(&scenario(), "2026-10-04", 8);
    let f = &g.factors;
    assert_eq!((f.adherence, f.completion, f.protein, f.surplus, f.overload), (0.5, 1.0, 0.8, 0.7, 1.0));
    // training 0.75 → base 0.75·0.55 + 0.8·0.25 + 0.7·0.2 = 0.7525
    // point = (2.5 ÷ 55) · 7 · 0.7525 = 0.2394
    assert_eq!((g.weeks, g.days), (8, 7));
    assert_eq!(g.quality, 0.75);
    assert_eq!(g.point, 0.24);
    assert_eq!(g.lo, 0.2);
    assert_eq!(g.hi, 0.28);
}

#[test]
fn the_estimate_scales_with_the_window_and_has_no_cap() {
    // a long-standing trainee: same week of data, but the 12-week window covers
    // 84 days, and missed sessions across it pull adherence down
    let d = with_profile(scenario(), "2025-01-01", 0.35);
    let g = adjusted_gain(&d, "2026-10-04", 12);
    assert_eq!(g.days, 84);
    assert!(g.factors.adherence < 0.1, "1 of 24 scheduled sessions trained");
    let full = with_profile(dataset(vec![]), "2025-01-01", 0.35);
    // nothing scheduled: quality = 0.55 + 0.8·0.25 + 0.7·0.2 = 0.89, and 84 days
    // runs past the old block's 2.5 kg ceiling because there is no cap any more
    let g = adjusted_gain(&full, "2026-10-04", 12);
    assert!((g.point - 2.5 / 55.0 * 84.0 * 0.89).abs() < 0.01);
    assert!(g.point > 2.5);
}

#[test]
fn window_start_is_rolling_and_clamped_to_training_since() {
    let old = with_profile(scenario(), "2026-01-01", 0.35);
    assert_eq!(window_start(&old, "2026-10-04", 8), "2026-08-10");
    assert_eq!(window_start(&old, "2026-10-04", 1), "2026-09-28");
    assert_eq!(window_start(&scenario(), "2026-10-04", 4), "2026-09-28");
}

#[test]
fn vacation_excuses_a_missed_session() {
    let mut d = scenario();
    let mut wed = DayLog::empty("2026-09-30");
    wed.vacation = true;
    d.logs.insert(wed.date.clone(), wed);
    assert_eq!(adjusted_gain(&d, "2026-10-04", 8).factors.adherence, 1.0);
}

#[test]
fn skipped_exercises_pull_completion_down() {
    let mut d = scenario();
    let mut mon = log("2026-09-28", &[("mon-a", vec![s(100.0, 10)])]);
    mon.skipped.insert("mon-a".into());
    d.logs.insert(mon.date.clone(), mon);
    // skipped exercise still has a completed set, so the day counts as trained,
    // but its sets count 0 of 3
    assert_eq!(adjusted_gain(&d, "2026-10-04", 8).factors.completion, 0.0);
}

#[test]
fn surplus_and_overload_factors() {
    assert_eq!(surplus_factor(None, 0.35), 0.7);
    assert_eq!(surplus_factor(Some(0.2), 0.35), 1.0);
    assert_eq!(surplus_factor(Some(0.1), 0.35), 0.7);
    assert_eq!(surplus_factor(Some(-0.1), 0.35), 0.4);
    let mut d = scenario();
    // a second, lighter Monday: tracked 1, improved 0 → 0.85
    d.logs.insert("2026-10-05".into(), log("2026-10-05", &[("mon-a", vec![s(90.0, 8)])]));
    assert!((overload_factor(&d, "2026-09-28", "2026-10-05") - 0.85).abs() < 1e-9);
    // only sessions inside the window count: one point → untracked → 1.0
    assert!((overload_factor(&d, "2026-10-01", "2026-10-05") - 1.0).abs() < 1e-9);
}

#[test]
fn overload_ignores_sessions_before_the_window() {
    let mut d = with_profile(scenario(), "2026-01-01", 0.35);
    d.logs.insert("2026-09-21".into(), log("2026-09-21", &[("mon-a", vec![s(120.0, 10)])]));
    assert_eq!(adjusted_gain(&d, "2026-10-04", 1).factors.overload, 1.0);
    assert_eq!(adjusted_gain(&d, "2026-10-04", 2).factors.overload, 0.85);
}

#[test]
fn training_profile_defaults() {
    let none = training_profile(&dataset(vec![]), "2026-10-06");
    assert_eq!((none.since.as_str(), none.target_weekly_gain), ("2026-10-06", 0.35));
    let mut d = scenario();
    d.profile = None;
    assert_eq!(training_profile(&d, "2026-10-06").since, "2026-09-28", "falls back to the first log");
    assert_eq!(training_profile(&scenario(), "2026-10-06").since, "2026-09-28");
}
