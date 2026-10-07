use super::*;
use crate::modules::workouts::calc::strength::*;
use crate::modules::workouts::model::LoadMode::{BwPlus, Weighted};

fn fixture() -> (Dataset, Exercise) {
    let a = ex("mon-a", 2, 5, 8, Weighted);
    let d = with_logs(
        dataset(vec![wd("mon", 1, vec![a.clone()])]),
        vec![
            log("2026-09-07", &[("mon-a", vec![s(100.0, 5), s(95.0, 5)])]),
            // 100×6: epley 120, brzycki 116.13 → 118
            log("2026-09-14", &[("mon-a", vec![s(100.0, 6)])]),
            log("2026-09-21", &[("mon-a", vec![s(100.0, 5)])]),
            log("2026-09-22", &[("other", vec![s(1.0, 1)])]),
        ],
    );
    (d, a)
}

#[test]
fn history_best_and_prs() {
    let (d, a) = fixture();
    let h = exercise_history(&d, &a);
    let scores: Vec<f64> = h.iter().map(|x| x.score).collect();
    assert_eq!(scores, vec![115.0, 118.0, 115.0]);
    assert_eq!(best_session(&h).map(|b| b.date.as_str()), Some("2026-09-14"));
    assert!(!is_pr(&d, &a, "2026-09-07"));
    assert!(is_pr(&d, &a, "2026-09-14"));
    assert!(!is_pr(&d, &a, "2026-09-21"));
    assert!(!is_pr(&d, &a, "2026-09-22"), "no session that day");
    let marks: Vec<bool> = history_with_prs(&h).iter().map(|p| p.pr).collect();
    assert_eq!(marks, vec![false, true, false]);
}

#[test]
fn single_session_is_never_a_pr() {
    let a = ex("x", 1, 5, 8, Weighted);
    let d = with_logs(dataset(vec![]), vec![log("2026-09-07", &[("x", vec![s(50.0, 5)])])]);
    assert!(!is_pr(&d, &a, "2026-09-07"));
}

#[test]
fn last_session_and_performance() {
    let (d, a) = fixture();
    let (date, sets) = last_session_sets(&d, &a, "2026-09-21").unwrap();
    assert_eq!(date, "2026-09-14");
    assert_eq!(sets.len(), 1);
    assert!(last_session_sets(&d, &a, "2026-09-07").is_none());
    let (date, top) = last_performance(&d, &a, "2026-09-30").unwrap();
    assert_eq!((date, top.reps), ("2026-09-21", Some(5)));
}

#[test]
fn bw_plus_history_folds_in_carried_bodyweight() {
    let p = ex("pull", 3, 6, 8, BwPlus);
    let d = with_weights(
        with_logs(dataset(vec![]), vec![log("2026-09-10", &[("pull", vec![s(10.0, 8)])])]),
        &[("2026-09-01", 70.0)],
    );
    let h = exercise_history(&d, &p);
    assert_eq!(h[0].score, 100.0);
    assert_eq!(h[0].weight, 10.0);
}
