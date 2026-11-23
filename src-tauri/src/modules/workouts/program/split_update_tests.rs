use super::*;
use crate::core::personal::{ExerciseChange, PoolChange};
use crate::modules::workouts::repo::load::load_pools;
use crate::modules::workouts::repo::program::put_version;
use crate::modules::workouts::seed::{config, program::latest_program, seed_from, seed_if_empty};

const BENCH: &str = "Paused bench";
const CALF: &str = "Calf raise on leg press";
const RDL_NOTE: &str = "Hinge slowly; a back extension stands in when the bar is taken.";

fn change(name: &str, day: Option<&str>) -> ExerciseChange {
    ExerciseChange { name: name.into(), day: day.map(Into::into), ..Default::default() }
}

/// An invented update shaped like a real one: a cut, a rename, a note on
/// every RDL, Saturday's RDL set to 2×6–8, and three pools.
fn update() -> SplitUpdate {
    let pool = |id: &str, lifts: &[&str]| PoolChange { id: id.into(), pool: lifts.iter().map(|s| s.to_string()).collect() };
    SplitUpdate {
        date: "2026-10-24".into(),
        cut_patterns: vec!["hpress_str".into()],
        cut_names: vec![BENCH.into()],
        changes: vec![
            ExerciseChange { rename: Some(CALF.into()), ..change("Calf raise", None) },
            ExerciseChange { note: Some(RDL_NOTE.into()), ..change("RDL", None) },
            ExerciseChange { sets: Some(2), rep_low: Some(6), rep_high: Some(8), ..change("RDL", Some("sat")) },
        ],
        pools: vec![
            pool("hpress_str", &[BENCH]),
            pool("squat", &["Bulgarian split squat", "Back squat", "Leg press (bilateral)"]),
            pool("hinge", &["RDL", "Hip thrust"]),
        ],
    }
}

fn run(c: &Connection, today: &str, force: bool) -> AppResult<bool> {
    apply_updates(c, today, force, &[update()])
}

fn upd(p: Vec<WorkoutDay>) -> Vec<WorkoutDay> {
    updated(p, &[update()])
}

fn is_bench(e: &Exercise) -> bool {
    is_cut(&update(), e)
}

/// The split as it stood on 2026-10-12: no bench, plain calf raise, Saturday RDL 2×8–10.
fn before_update() -> Vec<WorkoutDay> {
    latest_program(config())
        .into_iter()
        .map(|d| {
            let id = d.id.clone();
            let exercises = d
                .exercises
                .into_iter()
                .filter(|e| !is_bench(e))
                .map(|e| match norm_name(&e.name).as_str() {
                    "calf raise on leg press" => Exercise { name: "Calf raise".into(), ..e },
                    "rdl" if id == "sat" => Exercise { sets: 2, rep_low: 8, rep_high: 10, note: None, ..e },
                    _ => e,
                })
                .collect();
            WorkoutDay { exercises, ..d }
        })
        .collect()
}

fn day<'a>(p: &'a [WorkoutDay], id: &str) -> &'a WorkoutDay {
    p.iter().find(|d| d.id == id).expect("day present")
}

fn names(d: &WorkoutDay) -> Vec<&str> {
    d.exercises.iter().map(|e| e.name.as_str()).collect()
}

fn with_db(f: impl FnOnce(&mut Connection) -> AppResult<()>) {
    let db = crate::modules::test_db();
    db.with(|c| {
        seed_if_empty(c, "2026-09-28")?;
        put_version(c, "2026-10-12", &before_update())?;
        f(c)
    })
    .unwrap();
}

#[test]
fn update_lands_today_and_keeps_history() {
    with_db(|c| {
        assert!(run(c, "2026-10-24", false)?);
        let versions = load_versions(c)?;
        let old = &versions.iter().find(|v| v.from == "2026-10-12").unwrap().program;
        let new = &versions.iter().find(|v| v.from == "2026-10-24").unwrap().program;

        assert!(names(day(old, "wed")).contains(&"Calf raise"));
        for id in ["mon", "thu"] {
            assert!(!day(new, id).exercises.iter().any(is_bench));
            assert_eq!(names(day(new, id))[0], "Incline bench");
        }
        let rdl = day(new, "sat").exercises.iter().find(|e| e.name == "RDL").unwrap();
        assert_eq!((rdl.sets, rdl.rep_low, rdl.rep_high), (2, 6, 8));
        assert_eq!(rdl.note.as_deref(), Some(RDL_NOTE));
        let wed_rdl = day(new, "wed").exercises.iter().find(|e| e.name == "RDL").unwrap();
        assert_eq!((wed_rdl.sets, wed_rdl.rep_low, wed_rdl.rep_high), (3, 8, 10));
        assert!(names(day(new, "wed")).contains(&CALF) && names(day(new, "sat")).contains(&CALF));
        Ok(())
    });
}

#[test]
fn pools_match_the_new_split() {
    with_db(|c| {
        run(c, "2026-10-24", false)?;
        let pools = load_pools(c)?;
        let pool = |id: &str| pools.iter().find(|p| p.id == id).unwrap().pool.clone();
        assert_eq!(pool("hpress_str"), [BENCH]);
        assert_eq!(pool("squat"), ["Bulgarian split squat", "Back squat", "Leg press (bilateral)"]);
        assert_eq!(pool("hinge"), ["RDL", "Hip thrust"]);
        assert!(pools.iter().find(|p| p.id == "hpress_str").unwrap().pinned);
        Ok(())
    });
}

fn with_bench(p: Vec<WorkoutDay>) -> Vec<WorkoutDay> {
    p.into_iter()
        .map(|mut d| {
            if d.id == "mon" {
                let mut bench = d.exercises[0].clone();
                bench.id = "mon-paused-bench".into();
                bench.name = BENCH.into();
                bench.pattern = Some("hpress_str".into());
                d.exercises.insert(0, bench);
            }
            d
        })
        .collect()
}

#[test]
fn runs_once_unless_forced() {
    with_db(|c| {
        assert!(run(c, "2026-10-24", false)?);
        // The owner renames calf raise back by hand; a plain launch leaves it.
        edit_today(c, "2026-10-30", |p| {
            Ok(p.into_iter()
                .map(|mut d| {
                    for e in &mut d.exercises {
                        if e.name == CALF {
                            e.name = "Calf raise".into();
                        }
                    }
                    d
                })
                .collect())
        })?;
        assert!(!run(c, "2026-10-30", false)?);
        let today = program_at(&load_versions(c)?, "2026-10-30").to_vec();
        assert!(names(day(&today, "wed")).contains(&"Calf raise"));
        // An import forces it again.
        assert!(run(c, "2026-10-30", true)?);
        assert!(!run(c, "2026-10-30", true)?);
        Ok(())
    });
}

#[test]
fn bench_is_cut_on_every_launch_but_history_keeps_it() {
    with_db(|c| {
        // A later build added bench back, and the update is marked applied.
        put_version(c, "2026-10-24", &with_bench(upd(before_update())))?;
        settings::set(c, &applied_key(&update()), &Value::Bool(true))?;
        assert!(run(c, "2026-10-24", false)?);
        assert!(!run(c, "2026-10-24", false)?);
        let versions = load_versions(c)?;
        let today = &versions.iter().find(|v| v.from == "2026-10-24").unwrap().program;
        assert!(!day(today, "mon").exercises.iter().any(is_bench));
        // A backup that still has bench loses it again on a later day.
        put_version(c, "2026-11-02", &with_bench(upd(before_update())))?;
        assert!(run(c, "2026-11-03", false)?);
        let later = program_at(&load_versions(c)?, "2026-11-03").to_vec();
        assert!(!day(&later, "mon").exercises.iter().any(is_bench));
        assert!(load_versions(c)?.iter().any(|v| v.from == "2026-11-02" && day(&v.program, "mon").exercises.iter().any(is_bench)));
        Ok(())
    });
}

#[test]
fn updated_is_idempotent() {
    let once = upd(before_update());
    assert_eq!(upd(once.clone()), once);
}

#[test]
fn a_config_without_the_updated_pools_or_a_program_still_launches() {
    let mut c = crate::modules::test_conn();
    seed_from(&mut c, "2026-09-28", &crate::core::personal::Workouts::default()).unwrap();
    assert!(!run(&c, "2026-10-24", false).unwrap());
    assert!(load_pools(&c).unwrap().is_empty(), "no pool is created");
    assert!(!run(&c, "2026-10-25", true).unwrap());
}

#[test]
fn a_config_without_split_updates_leaves_the_program_and_pools_alone() {
    with_db(|c| {
        let (versions, pools) = (load_versions(c)?, load_pools(c)?);
        assert!(config().split_updates.is_empty());
        assert!(!apply_split_update(c, "2026-10-24", false)?);
        assert!(!apply_updates(c, "2026-10-24", true, &crate::core::personal::example().workouts.split_updates)?);
        assert_eq!((load_versions(c)?, load_pools(c)?), (versions, pools));
        Ok(())
    });
}
