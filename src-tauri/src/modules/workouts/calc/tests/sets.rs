use super::*;
use crate::modules::workouts::calc::sets::*;
use crate::modules::workouts::calc::{fmt_kg, js_round, num_str, round_to, to_fixed};
use crate::modules::workouts::model::LoadMode::{Bw, BwPlus, Weighted};

#[test]
fn js_number_helpers() {
    assert_eq!(js_round(2.5), 3.0);
    assert_eq!(js_round(-2.5), -2.0);
    assert_eq!(js_round(2.4999), 2.0);
    assert_eq!(to_fixed(8.25, 1), "8.3");
    assert_eq!(to_fixed(6.666_666, 1), "6.7");
    assert_eq!(to_fixed(0.5, 2), "0.50");
    assert_eq!(to_fixed(-1.234, 2), "-1.23");
    assert_eq!(round_to(0.7525000000000001, 2), 0.75);
    assert_eq!(num_str(60.0), "60");
    assert_eq!(num_str(62.5), "62.5");
    assert_eq!(fmt_kg(2.5), "2.5kg");
    assert_eq!(fmt_kg(65.0), "65kg");
    assert_eq!(fmt_kg(1.25), "1.25kg");
}

#[test]
fn e1rm_is_rounded_average_of_epley_and_brzycki() {
    assert_eq!(estimate_1rm(100.0, 1.0), 100.0);
    assert_eq!(estimate_1rm(0.0, 5.0), 0.0);
    assert_eq!(estimate_1rm(100.0, 0.0), 0.0);
    // epley 116.67, brzycki 112.5 → 114.58
    assert_eq!(estimate_1rm(100.0, 5.0), 115.0);
    // epley 76, brzycki 74.48 → 75.24
    assert_eq!(estimate_1rm(60.0, 8.0), 75.0);
    // both 66.67
    assert_eq!(estimate_1rm(50.0, 10.0), 67.0);
    // ≥ 37 reps: brzycki falls back to epley (223.33)
    assert_eq!(estimate_1rm(100.0, 37.0), 223.0);
    assert_eq!(estimate_1rm(62.4, 1.0), 62.0);
}

#[test]
fn set_completion_per_load_mode() {
    let w = ex("a", 3, 8, 12, Weighted);
    let b = ex("b", 3, 8, 12, Bw);
    let bp = ex("c", 3, 8, 12, BwPlus);
    assert!(set_complete(&w, &s(60.0, 8)));
    assert!(!set_complete(&w, &reps(8)));
    assert!(set_complete(&b, &reps(8)));
    assert!(set_complete(&bp, &reps(8)));
    let skipped = SetEntry { weight: Some(60.0), reps: Some(8), skipped: true };
    assert!(!set_complete(&w, &skipped));
    assert!(set_complete(&w, &s(0.0, 8)), "0 kg is an entered weight");
}

#[test]
fn set_score_per_load_mode() {
    assert_eq!(set_score(&ex("b", 3, 8, 12, Bw), &s(20.0, 12), 70.0), 12.0);
    assert_eq!(set_score(&ex("a", 3, 8, 12, Weighted), &s(100.0, 5), 70.0), 115.0);
    // bw_plus: load = 70 + 10 = 80 × 8 → epley 101.33, brzycki 99.31 → 100
    assert_eq!(set_score(&ex("c", 3, 8, 12, BwPlus), &s(10.0, 8), 70.0), 100.0);
    // no known load → reps
    assert_eq!(set_score(&ex("c", 3, 8, 12, BwPlus), &reps(9), 0.0), 9.0);
}

fn verdict_of(e: &Exercise, r: &[i64]) -> Verdict {
    let sets: Vec<SetEntry> = r.iter().map(|x| s(60.0, *x)).collect();
    progression(&log("2026-09-07", &[(e.id.as_str(), sets)]), e)
}

#[test]
fn ranged_verdicts() {
    let e = ex("a", 3, 8, 12, Weighted);
    let v = verdict_of(&e, &[12, 12, 12]);
    assert_eq!((v.kind, v.label.as_str()), ("advance", "add weight ↑"));
    assert_eq!(v.reason, "avg 12 reps — topped the 8–12 range. add weight next session.");
    let v = verdict_of(&e, &[10, 9, 8]);
    assert_eq!((v.kind, v.label.as_str()), ("hold", "in range"));
    assert_eq!(v.reason, "avg 9 reps — in range. hold the weight and climb toward 12.");
    let v = verdict_of(&e, &[7, 7, 6]);
    assert_eq!((v.kind, v.label.as_str()), ("reduce", "drop weight"));
    assert_eq!(v.reason, "avg 6.7 reps — under the 8 floor. weight's too high, drop it a little.");
    let v = verdict_of(&e, &[10, 10]);
    assert_eq!((v.kind, v.reason.as_str()), ("partial", "2/3 sets — log them all for a read."));
    assert_eq!(verdict_of(&e, &[]).kind, "empty");
    // toFixed tie: 8.25 → "8.3"
    let four = ex("a", 4, 8, 12, Weighted);
    assert_eq!(verdict_of(&four, &[8, 8, 8, 9]).reason, "avg 8.3 reps — in range. hold the weight and climb toward 12.");
}

#[test]
fn fixed_rep_verdicts() {
    let e = ex("a", 3, 8, 8, Weighted);
    let v = verdict_of(&e, &[8, 8, 8]);
    assert_eq!(v.reason, "avg 8 reps — hit 8 across all sets. add weight next session.");
    let v = verdict_of(&e, &[7, 7, 7]);
    assert_eq!((v.kind, v.label.as_str()), ("hold", "on target"));
    assert_eq!(v.reason, "avg 7 reps — on the 8 target. hold and keep them clean.");
    let v = verdict_of(&e, &[6, 7, 6]);
    assert_eq!(v.reason, "avg 6.3 reps — a couple short of 8. ease the weight a touch.");
}

#[test]
fn bodyweight_verdicts() {
    let e = ex("b", 3, 12, 12, Bw);
    let run = |r: &[i64]| {
        let sets: Vec<SetEntry> = r.iter().map(|x| reps(*x)).collect();
        progression(&log("2026-09-07", &[("b", sets)]), &e)
    };
    let v = run(&[12, 12, 12]);
    assert_eq!((v.kind, v.label.as_str()), ("hold", "on target"));
    let v = run(&[13, 13, 13]);
    assert_eq!((v.kind, v.label.as_str()), ("advance", "add reps ↑"));
    assert_eq!(v.reason, "avg 13 reps — clearing 12. add reps or a harder variation.");
    let v = run(&[10, 10, 10]);
    assert_eq!((v.kind, v.label.as_str()), ("reduce", "build up"));
    assert_eq!(v.reason, "avg 10 reps — short of 12. keep building toward it.");
    // bw_plus progresses by load like a weighted lift
    let bp = ex("c", 3, 6, 8, BwPlus);
    let v = progression(&log("d", &[("c", vec![reps(8), reps(8), reps(8)])]), &bp);
    assert_eq!(v.label, "add weight ↑");
}

#[test]
fn top_set_volume_and_progress() {
    let a = ex("a", 3, 8, 12, Weighted);
    let b = ex("b", 3, 8, 12, Bw);
    let c = ex("c", 3, 6, 8, BwPlus);
    let l = log("2026-09-07", &[
        ("a", vec![s(100.0, 5), s(90.0, 10), SetEntry::default()]),
        ("b", vec![reps(12), reps(12)]),
        ("c", vec![s(10.0, 8)]),
    ]);
    // 90×10 scores 120 > 100×5's 115
    assert_eq!(top_set(Some(&l), &a).and_then(|s| s.weight), Some(90.0));
    let day = wd("mon", 1, vec![a.clone(), b.clone(), c.clone()]);
    assert_eq!(session_volume(&l, &day), 500.0 + 900.0 + 80.0);
    let p = workout_progress(&l, &day);
    assert_eq!((p.done, p.total, p.skipped), (5, 9, 0));
    let mut skipped = l.clone();
    skipped.skipped.insert("b".into());
    let p = workout_progress(&skipped, &day);
    assert_eq!((p.done, p.total, p.skipped), (3, 6, 1));
    assert!(trained(&l, &day));
}
