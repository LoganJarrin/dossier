use std::sync::Arc;

use rusqlite::Connection;
use serde_json::Value;

use super::*;
use crate::modules::workouts::import::apply::{self, Mode};
use crate::modules::workouts::import::parse::Imported;
use crate::modules::workouts::log;
use crate::modules::workouts::model::{FoodEntry, HabitStatus, SetEntry, TrainingProfile};
use crate::modules::workouts::program::{self as program_ops, split_update, ProgramOp};
use crate::modules::workouts::repo::logs::ExField;
use crate::modules::workouts::repo::{diet, habits, logs, profile, program, rotation, settings};
use crate::modules::workouts::seed::{self, HABIT_CREATINE};

const DAY: &str = "2026-11-02";

fn conn() -> Connection {
    let mut c = crate::modules::test_conn();
    seed::seed_if_empty(&mut c, "2026-10-01").unwrap();
    c
}

fn set(w: f64, r: i64) -> SetEntry {
    SetEntry { weight: Some(w), reps: Some(r), skipped: false }
}

fn food() -> FoodEntry {
    FoodEntry { id: "f1".into(), name: "Oats".into(), protein: 10.0, calories: 300.0 }
}

#[test]
fn a_hit_returns_the_same_dataset_until_the_version_moves() {
    let c = conn();
    let cache = DatasetCache::new();
    let a = cache.get(&c).unwrap();
    let b = cache.get(&c).unwrap();
    assert!(Arc::ptr_eq(&a, &b));
    cache.mark_changed();
    let after = cache.get(&c).unwrap();
    assert!(!Arc::ptr_eq(&a, &after));
    assert!(Arc::ptr_eq(&after, &cache.get(&c).unwrap()));
}

#[test]
fn a_miss_inside_a_transaction_is_not_kept() {
    let mut c = conn();
    let cache = DatasetCache::new();
    let tx = c.transaction().unwrap();
    let inside = cache.get(&tx).unwrap();
    drop(tx);
    assert!(!Arc::ptr_eq(&inside, &cache.get(&c).unwrap()), "a rolled-back transaction leaves nothing cached");
}

#[test]
fn a_set_tap_is_seen_by_the_next_load() {
    let c = conn();
    let before = load_cached(&c).unwrap();
    assert!(Arc::ptr_eq(&before, &load_cached(&c).unwrap()));
    log::log_set(&c, DAY, "not-in-program", 0, &set(40.0, 10)).unwrap();
    let after = load_cached(&c).unwrap();
    assert!(!Arc::ptr_eq(&before, &after));
    assert_eq!(after.logs[DAY].sets["not-in-program"], vec![set(40.0, 10)]);
}

type Write = fn(&mut Connection) -> AppResult<()>;

/// One entry per function that writes a `workouts_*` table.
const WRITES: &[(&str, Write)] = &[
    ("logs::touch_day", |c| logs::touch_day(c, DAY)),
    ("logs::put_set", |c| logs::put_set(c, DAY, "k", 0, 3, &set(50.0, 8))),
    ("logs::put_ex_field", |c| logs::put_ex_field(c, DAY, "k", ExField::Note, "n", false)),
    ("logs::put_day", |c| logs::put_day(c, DAY, false, "n", "")),
    ("logs::put_exercise_log", |c| logs::put_exercise_log(c, DAY, "k", true, "", "", "")),
    ("logs::set_vacation", |c| logs::set_vacation(c, DAY, true)),
    ("logs::set_notes", |c| logs::set_notes(c, DAY, "n")),
    ("logs::put_meal_status", |c| logs::put_meal_status(c, DAY, "m", Some("eaten"))),
    ("logs::put_meal_alt", |c| logs::put_meal_alt(c, DAY, "m", &food())),
    ("logs::clear_meal_alt", |c| logs::clear_meal_alt(c, DAY, "m")),
    ("logs::add_food", |c| logs::add_food(c, DAY, &food())),
    ("logs::remove_food", |c| logs::remove_food(c, "f1")),
    ("logs::save_food", |c| logs::save_food(c, &food()).map(|_| ())),
    ("logs::delete_saved_food", |c| logs::delete_saved_food(c, "f1")),
    ("logs::put_habit", |c| logs::put_habit(c, HABIT_CREATINE, DAY, Some(HabitStatus::Done))),
    ("logs::put_weight", |c| logs::put_weight(c, DAY, 80.0)),
    ("logs::delete_weight", |c| logs::delete_weight(c, DAY)),
    ("logs::put_swap", |c| logs::put_swap(c, "k", Some(("Other", DAY)))),
    ("program::put_version", |c| {
        let latest = program::load_versions(c)?.pop().expect("seeded");
        program::put_version(c, DAY, &latest.program)
    }),
    ("program::delete_version", |c| program::delete_version(c, "2099-01-01")),
    ("program::delete_all", |c| program::delete_all(c)),
    ("diet::put_diet_version", |c| {
        let d = diet::load_diets(c)?.remove(0);
        diet::put_diet_version(c, &d)
    }),
    ("diet::delete_diet_version", |c| diet::delete_diet_version(c, "2099-01-01").map(|_| ())),
    ("rotation::insert", |c| rotation::insert(c, "squat", "A", "B", DAY)),
    ("rotation::delete", |c| rotation::delete(c, 1)),
    ("settings::set", |c| settings::set(c, settings::AUTOFILL, &Value::Bool(true))),
    ("profile::save_profile", |c| {
        profile::save_profile(c, &TrainingProfile { since: DAY.into(), target_weekly_gain: 0.25 })
    }),
    ("habits::insert_habit", |c| habits::insert_habit(c, "h-x", "Walk", "", "daily")),
    ("habits::update_habit", |c| habits::update_habit(c, HABIT_CREATINE, "C", "", "daily", false).map(|_| ())),
    ("seed::ensure_backup_habits", |c| seed::ensure_backup_habits(c)),
    ("seed::seed_if_empty", |_| seed::seed_if_empty(&mut crate::modules::test_conn(), DAY)),
    ("split_update::apply_updates", |c| {
        let pools = vec![crate::core::personal::PoolChange { id: "squat".into(), pool: vec!["Back squat".into()] }];
        let u = crate::core::personal::SplitUpdate { date: "2026-10-24".into(), pools, ..Default::default() };
        split_update::apply_updates(c, DAY, true, &[u]).map(|_| ())
    }),
    ("import::apply", |c| apply::apply(c, &Imported::default(), Mode::Merge, "json").map(|_| ())),
    ("log::log_set", |c| log::log_set(c, DAY, "k", 0, &set(50.0, 8))),
    ("program::edit", |c| program_ops::edit(c, DAY, &ProgramOp::ResetDay { day_id: "wed".into() })),
];

#[test]
fn every_write_path_moves_the_version() {
    for (name, write) in WRITES {
        let mut c = conn();
        let before = version();
        write(&mut c).unwrap_or_else(|e| panic!("{name} failed: {e:?}"));
        assert!(version() > before, "{name} wrote without marking the cache stale");
    }
}

#[test]
fn fill_from_last_moves_the_version() {
    let mut c = conn();
    log::log_set(&c, "2026-10-26", "not-in-program", 0, &set(40.0, 10)).unwrap();
    let before = version();
    assert_eq!(log::fill_from_last(&mut c, DAY, "not-in-program", 3).unwrap(), 1);
    assert!(version() > before);
}

#[test]
fn a_load_that_overlaps_a_write_is_not_kept() {
    let c = conn();
    let cache = DatasetCache::new();
    let during = cache
        .get_with(&c, |c| {
            cache.mark_changed();
            crate::modules::workouts::repo::load::load_dataset(c)
        })
        .unwrap();
    let next = cache.get(&c).unwrap();
    assert!(!Arc::ptr_eq(&during, &next), "a load that saw the version move must not be cached");
    assert!(Arc::ptr_eq(&next, &cache.get(&c).unwrap()));
}

#[test]
fn a_write_guard_marks_stale_on_entry_and_on_drop() {
    let start = version();
    let g = write_guard();
    assert_eq!(version(), start + 1);
    drop(g);
    assert_eq!(version(), start + 2);
}
