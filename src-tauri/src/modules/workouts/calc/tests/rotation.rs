use super::*;
use crate::modules::workouts::calc::rotation::*;
use crate::modules::workouts::model::LoadMode::Weighted;
use crate::modules::workouts::model::ProgramVersion;

fn row(name: &str) -> Exercise {
    let mut e = named(ex("mon-row", 2, 6, 8, Weighted), name);
    e.pattern = Some("hpull".into());
    e
}

fn data_with(name: &str, weeks: &[(&str, Vec<SetEntry>)]) -> Dataset {
    let logs = weeks.iter().map(|(d, sets)| log(d, &[("mon-row", sets.clone())])).collect();
    with_logs(dataset(vec![wd("mon", 1, vec![row(name)])]), logs)
}

fn status(d: &Dataset, end: &str) -> PatternStatus {
    pattern_statuses(d, end).into_iter().find(|s| s.id == "hpull").expect("hpull present")
}

#[test]
fn recommendations_keep_their_wire_strings() {
    let all = [Reco::Add, Reco::Hold, Reco::Rotate, Reco::Calibrate, Reco::Exhausted];
    assert_eq!(serde_json::to_value(all).unwrap(), serde_json::json!(["add", "hold", "rotate", "calibrate", "exhausted"]));
}

#[test]
fn names_and_pools() {
    let pools = crate::modules::workouts::seed::pattern_pools(crate::modules::workouts::seed::config());
    assert_eq!(pattern_for_name(&pools, "seated LOW-row").map(|p| p.id.as_str()), Some("hpull"));
    assert_eq!(pool_index_of_name(&pools[6].pool, "rdl"), Some(0));
}

#[test]
fn two_flat_weeks_rotate() {
    let d = data_with("Seated low row", &[
        ("2026-09-07", vec![s(60.0, 8), s(60.0, 8)]),
        ("2026-09-14", vec![s(60.0, 7), s(60.0, 7)]),
        ("2026-09-21", vec![s(60.0, 7), s(60.0, 6)]),
    ]);
    let st = status(&d, "2026-09-27");
    assert_eq!((st.weeks, st.stall_weeks, st.working_weight), (3, 2, Some(60.0)));
    assert_eq!(st.reco, Reco::Rotate);
    assert_eq!(st.next.as_deref(), Some("T-bar row"));
    assert_eq!(st.detail, "stalled 2 weeks — rotate to T-bar row, starting ~10% lighter to calibrate.");
    assert_eq!(rotation_target(&d, "hpull", "2026-09-27"), Some(("Seated low row".into(), "T-bar row".into())));
    assert_eq!(st.day_ids, vec!["mon".to_string()]);
}

#[test]
fn a_fresh_rotation_calibrates_instead_of_asking_to_rotate_again() {
    let mut d = data_with("Seated low row", &[
        ("2026-09-07", vec![s(60.0, 8), s(60.0, 8)]),
        ("2026-09-14", vec![s(60.0, 7), s(60.0, 7)]),
        ("2026-09-21", vec![s(60.0, 7), s(60.0, 6)]),
    ]);
    assert_eq!(status(&d, "2026-09-27").reco, Reco::Rotate);
    // The owner rotates on 09-28; the new lift has no weeks of its own yet.
    d.versions.push(ProgramVersion { from: "2026-09-28".into(), program: vec![wd("mon", 1, vec![row("T-bar row")])] });
    let st = status(&d, "2026-09-28");
    assert_eq!((st.active.as_str(), st.reco, st.weeks, st.stall_weeks), ("T-bar row", Reco::Calibrate, 0, 0));
    assert_eq!(st.working_weight, None, "the old lift's weight is not the new one's");
}

#[test]
fn one_flat_week_holds() {
    let d = data_with("Seated low row", &[
        ("2026-09-07", vec![s(60.0, 8), s(60.0, 8)]),
        ("2026-09-14", vec![s(60.0, 7), s(60.0, 7)]),
    ]);
    let st = status(&d, "2026-09-20");
    assert_eq!((st.reco, st.stall_weeks), (Reco::Hold, 1));
    assert_eq!(st.detail, "one flat week — one more with no move and it rotates.");
}

#[test]
fn clearing_the_top_earns_a_jump() {
    let d = data_with("Seated low row", &[
        ("2026-09-07", vec![s(60.0, 7), s(60.0, 7)]),
        ("2026-09-14", vec![s(62.5, 8), s(62.5, 8)]),
    ]);
    let st = status(&d, "2026-09-20");
    assert!(st.earned_increase);
    assert_eq!(st.reco, Reco::Add);
    assert_eq!(st.detail, "cleared the top — add 2.5kg next week (→ 65kg).");
}

#[test]
fn baseline_and_vacation_weeks() {
    let d = data_with("Seated low row", &[("2026-09-07", vec![s(60.0, 7), s(60.0, 7)])]);
    let st = status(&d, "2026-09-20");
    assert_eq!(st.reco, Reco::Calibrate);
    assert_eq!(st.detail, "building a baseline — log one more week to read progress.");
    let mut v = d.clone();
    v.logs.get_mut("2026-09-07").unwrap().vacation = true;
    assert_eq!(status(&v, "2026-09-20").detail, "no logged weeks yet — first sessions calibrate the working weight.");
    // sessions after `end` are ignored
    assert_eq!(status(&d, "2026-09-06").weeks, 0);
}

#[test]
fn exhausted_pool() {
    let d = data_with("Chest-supported row", &[
        ("2026-09-07", vec![s(60.0, 8), s(60.0, 8)]),
        ("2026-09-14", vec![s(60.0, 7), s(60.0, 7)]),
        ("2026-09-21", vec![s(60.0, 7), s(60.0, 7)]),
    ]);
    let st = status(&d, "2026-09-27");
    assert_eq!(st.reco, Reco::Exhausted);
    assert_eq!(st.detail, "stalled 2 weeks — pool exhausted; deload or cycle back to Seated low row.");
    assert_eq!(rotation_target(&d, "hpull", "2026-09-27"), None);
}

#[test]
fn pinned_patterns_never_rotate() {
    let mut bench = named(ex("mon-bench", 2, 5, 5, Weighted), "Paused bench");
    bench.pattern = Some("hpress_str".into());
    let logs = vec![
        log("2026-09-07", &[("mon-bench", vec![s(80.0, 5), s(80.0, 5)])]),
        log("2026-09-14", &[("mon-bench", vec![s(80.0, 4), s(80.0, 4)])]),
        log("2026-09-21", &[("mon-bench", vec![s(80.0, 4), s(80.0, 4)])]),
    ];
    let d = with_logs(dataset(vec![wd("mon", 1, vec![bench])]), logs);
    let st = pattern_statuses(&d, "2026-09-27").remove(0);
    assert!(st.pinned && st.next.is_none());
    assert_eq!(st.reco, Reco::Hold);
    assert_eq!(st.detail, "holding — clear the top of the range on all sets, both days, to earn +2.5kg.");
    assert_eq!(rotation_target(&d, "hpress_str", "2026-09-27"), None);
}

#[test]
fn statuses_follow_pool_order_and_match_by_name() {
    let squat = named(ex("wed-sq", 3, 6, 8, Weighted), "Bulgarian split squat"); // untagged: matched by name
    let d = dataset(vec![wd("mon", 1, vec![row("Seated low row")]), wd("wed", 3, vec![squat])]);
    let ids: Vec<String> = pattern_statuses(&d, "2026-09-27").into_iter().map(|s| s.id).collect();
    assert_eq!(ids, vec!["hpull".to_string(), "squat".to_string()]);
}

#[test]
fn rename_pattern_rotates_and_undoes_only_the_rotated_lift() {
    let pools = crate::modules::workouts::seed::pattern_pools(crate::modules::workouts::seed::config());
    let squat = pool_by_id(&pools, "squat").expect("squat pool");
    let legs = |names: [&str; 2]| {
        vec![
            wd("wed", 3, vec![named(ex("wed-bss", 3, 6, 8, Weighted), names[0]), named(ex("wed-ext", 2, 10, 12, Weighted), "Leg extension")]),
            wd("sat", 6, vec![named(ex("sat-bss", 3, 6, 8, Weighted), names[1])]),
        ]
    };
    let names = |p: &[WorkoutDay]| p.iter().flat_map(|d| d.exercises.iter().map(|e| e.name.clone())).collect::<Vec<_>>();

    let rotated = rename_pattern(legs(["Bulgarian split squat", "Bulgarian split squat"]), squat, None, "Leg press (bilateral)");
    assert_eq!(names(&rotated), ["Leg press (bilateral)", "Leg extension", "Leg press (bilateral)"]);

    // Saturday was hand-swapped to Back squat; undo must leave it alone.
    let mixed = legs(["Leg press (bilateral)", "Back squat"]);
    let undone = rename_pattern(mixed, squat, Some("leg press (BILATERAL)"), "Bulgarian split squat");
    assert_eq!(names(&undone), ["Bulgarian split squat", "Leg extension", "Back squat"]);
    assert_eq!(undone[0].exercises[0].pattern.as_deref(), Some("squat"));
    assert_eq!(undone[0].exercises[1].pattern, None);
}
