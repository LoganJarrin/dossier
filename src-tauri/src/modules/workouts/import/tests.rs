//! Importer, export round-trip, seeding and program-fork tests against an
//! in-memory database, using a hand-written progress AppData fixture.

use serde_json::{json, Value};

use super::apply::Mode;
use super::{alias::fold_aliases, import_value, parse::parse_app_data};
use crate::core::db::Db;
use crate::modules::workouts::calc::diet::meal_totals;
use crate::modules::workouts::export::{bodyweight_csv, sets_csv, to_app_data};
use crate::modules::workouts::model::{HabitStatus, LoadMode, MealState};
use crate::modules::workouts::repo::{load::load_dataset, logs, program};
use crate::modules::workouts::seed;

const FIXTURE: &str = include_str!("fixture_appdata.json");

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).expect("fixture is valid JSON")
}

fn fresh_db() -> Db {
    let db = crate::modules::test_db();
    db.with(|c| seed::seed_if_empty(c, "2026-10-06")).unwrap();
    db
}

#[test]
fn parses_legacy_program_and_loose_values() {
    let imp = parse_app_data(&fixture()).unwrap();
    assert_eq!(imp.versions.len(), 1);
    assert_eq!(imp.versions[0].from, "2000-01-01");
    let mon = &imp.versions[0].program[0];
    assert_eq!(mon.exercises[1].mode, LoadMode::BwPlus);
    assert_eq!(mon.exercises[1].sets, 2, "string sets parsed");
    assert!(imp.warnings.iter().any(|w| w.contains("Legacy single `program`")));
    assert!(imp.warnings.iter().any(|w| w.contains("not-a-date")));
    assert_eq!(imp.logs.len(), 2);

    let l = &imp.logs["2026-09-07"];
    let inc = &l.sets["mon-incline"];
    assert_eq!((inc[0].weight, inc[0].reps), (Some(60.0), Some(8)));
    assert_eq!((inc[1].weight, inc[1].reps), (Some(62.5), Some(7)));
    assert!(inc[2].skipped);
    assert_eq!((l.sets["mon-pull"][0].weight, l.sets["mon-pull"][0].reps), (None, Some(10)));
    assert!(!l.sets.contains_key("mon-empty"));
    assert!(l.skipped.contains("mon-fly") && !l.skipped.contains("mon-pull") && !l.skipped.contains("cardio"));
    assert_eq!(l.habits.get("incline"), Some(&HabitStatus::Skipped));
    assert_eq!(l.habits.get("creatine"), Some(&HabitStatus::Done));
    assert_eq!(l.meals.get("breakfast"), Some(&MealState::Eaten));
    assert_eq!(l.meals.get("lunch"), Some(&MealState::Skipped));
    assert!(matches!(l.meals.get("dinner"), Some(MealState::Alt { alt }) if alt.name == "Pizza"));
    assert_eq!(l.extras[0].protein, 20.0);
    assert!(!l.ex_notes.contains_key("mon-pull"), "empty notes dropped");

    let v = &imp.logs["2026-09-08"];
    assert!(v.vacation);
    assert_eq!(v.habits.get("incline"), Some(&HabitStatus::Done));
    assert_eq!(imp.weights.len(), 2);
    assert_eq!(imp.weights[1].kg, 64.6);
    let p = imp.profile.as_ref().unwrap();
    assert_eq!((p.since.as_str(), p.target_weekly_gain), ("2026-09-01", 0.3), "programDays is ignored");
    assert_eq!(imp.swaps.len(), 1);
    assert_eq!(imp.saved_foods.len(), 1);
    assert_eq!(imp.autofill, Some(true));
}

#[test]
fn rejects_non_backups() {
    assert!(parse_app_data(&json!([1, 2])).is_err());
    assert!(parse_app_data(&json!({ "logs": {} })).is_err());
    // `{ data: AppData }` wrappers (the API response shape) are accepted
    let wrapped = parse_app_data(&json!({ "ok": true, "data": fixture() })).unwrap();
    assert_eq!(wrapped.logs.len(), 2, "the wrapped backup's own data is read");
}

#[test]
fn replace_import_counts_and_dataset() {
    let db = fresh_db();
    let report = db.with(|c| import_value(c, &fixture(), Mode::Replace, "json")).unwrap();
    let n = |k: &str| report.counts.get(k).copied().unwrap_or(0);
    assert_eq!(n("programVersions"), 1);
    assert_eq!(n("days"), 2);
    assert_eq!(n("sets"), 5);
    assert_eq!(n("exerciseLogs"), 3);
    assert_eq!(n("meals"), 3);
    assert_eq!(n("foods"), 1);
    assert_eq!(n("habitLogs"), 4);
    assert_eq!(n("bodyweight"), 2);
    assert_eq!((n("swaps"), n("savedFoods"), n("profile")), (1, 1, 1));

    let data = db.with(|c| load_dataset(c)).unwrap();
    // Nothing in the imported split needs the update, so no version is forked.
    assert_eq!(data.versions.len(), 1, "replace drops the seeded versions");
    assert!(data.autofill);
    assert_eq!(data.profile.as_ref().map(|p| p.since.as_str()), Some("2026-09-01"));
    let t = meal_totals(&data, &data.logs["2026-09-07"]);
    // the seeded plan's breakfast (820 / 42) + the dinner alternative + the bar
    assert_eq!((t.calories, t.protein, t.eaten, t.extras), (2270.0, 102.0, 2, 1));
    assert_eq!(data.swaps["mon-incline"].name, "DB press");
    let csv = sets_csv(&data);
    assert!(csv.contains("2026-09-07,mon-incline,Plate-loaded incline press,2,62.5,7,false"));
    assert!(csv.contains("2026-09-07,mon-pull,Neutral-grip pulldown,1,,10,false"));
    assert_eq!(bodyweight_csv(&data), "date,kg\n2026-09-07,64.2\n2026-09-08,64.6\n");
}

#[test]
fn export_round_trips_through_the_importer() {
    let a = fresh_db();
    a.with(|c| import_value(c, &fixture(), Mode::Replace, "json")).unwrap();
    let export = |db: &Db| {
        db.with(|c| {
            let data = load_dataset(c)?;
            let saved = logs::load_saved_foods(c)?;
            Ok(to_app_data(&data, &saved, "2026-10-06", "T"))
        })
        .unwrap()
    };
    let first = export(&a);
    assert_eq!(first["logs"]["2026-09-07"]["skipped"]["cardio"], json!(true));
    assert_eq!(first["logs"]["2026-09-07"]["sets"]["mon-incline"][1], json!({ "weight": "62.5", "reps": "7" }));
    assert_eq!(first["logs"]["2026-09-08"]["cardio"], json!(true));
    let b = fresh_db();
    b.with(|c| import_value(c, &first, Mode::Replace, "json")).unwrap();
    assert_eq!(first, export(&b));
}

#[test]
fn merge_keeps_local_days_and_replaces_imported_ones() {
    let db = fresh_db();
    db.with(|c| {
        logs::put_set(c, "2026-09-07", "mon-incline", 0, 3, &crate::modules::workouts::model::SetEntry {
            weight: Some(999.0),
            reps: Some(1),
            skipped: false,
        })?;
        logs::put_weight(c, "2026-09-20", 71.0)
    })
    .unwrap();
    db.with(|c| import_value(c, &fixture(), Mode::Merge, "json")).unwrap();
    let data = db.with(|c| load_dataset(c)).unwrap();
    assert_eq!(data.logs["2026-09-07"].sets["mon-incline"][0].weight, Some(60.0));
    assert_eq!(data.weights.len(), 3);
    // seeded 2000-01-01 version replaced by the import, seeded 2026-09-28 kept
    assert_eq!(data.versions.len(), 2);
    // the earlier "training since" wins: imported 2026-09-01 over seeded 2026-10-06
    assert_eq!(data.profile.as_ref().map(|p| p.since.as_str()), Some("2026-09-01"));
}

#[test]
fn merge_keeps_an_earlier_local_training_since() {
    use crate::modules::workouts::model::TrainingProfile;
    use crate::modules::workouts::repo::profile::save_profile;
    let db = fresh_db();
    db.with(|c| save_profile(c, &TrainingProfile { since: "2026-05-01".into(), target_weekly_gain: 0.2 }))
        .unwrap();
    db.with(|c| import_value(c, &fixture(), Mode::Merge, "json")).unwrap();
    let p = db.with(|c| load_dataset(c)).unwrap().profile.unwrap();
    assert_eq!((p.since.as_str(), p.target_weekly_gain), ("2026-05-01", 0.3));
}

#[test]
fn alias_ids_fold_onto_the_previous_version() {
    let v = json!({
        "logs": {
            "2026-09-01": { "sets": { "mon-incline": [{ "weight": "60", "reps": "8" }] } },
            "2026-09-29": { "sets": { "mon-xab12cd": [{ "weight": "62.5", "reps": "8" }] } }
        },
        "weights": [],
        "settings": {},
        "programVersions": [
            { "from": "2000-01-01", "program": [{ "id": "mon", "dow": 1, "title": "A", "tag": "", "exercises": [
                { "id": "mon-incline", "name": "Plate-loaded incline press", "sets": 1, "repLow": 6, "repHigh": 8 }
            ]}]},
            { "from": "2026-09-28", "program": [{ "id": "mon", "dow": 1, "title": "A", "tag": "", "exercises": [
                { "id": "mon-xab12cd", "name": "Incline bench", "sets": 1, "repLow": 6, "repHigh": 8 }
            ]}]},
            { "from": "2026-10-05", "program": [{ "id": "mon", "dow": 1, "title": "A", "tag": "", "exercises": [
                { "id": "mon-xab12cd", "name": "Incline bench", "sets": 2, "repLow": 6, "repHigh": 8 }
            ]}]}
        ]
    });
    let mut imp = parse_app_data(&v).unwrap();
    assert_eq!(fold_aliases(&mut imp), 1);
    assert_eq!(imp.versions[1].program[0].exercises[0].id, "mon-incline");
    assert_eq!(imp.versions[2].program[0].exercises[0].id, "mon-incline", "later clones follow");
    assert!(imp.logs["2026-09-29"].sets.contains_key("mon-incline"));
    assert!(!imp.logs["2026-09-29"].sets.contains_key("mon-xab12cd"));
}

#[test]
fn the_test_fixture_is_a_valid_config() {
    use crate::core::personal::{validate, Owner, PersonalConfig};
    let cfg = PersonalConfig { owner: Owner { name: "Test".into(), ..Default::default() }, workouts: seed::config().clone(), ..Default::default() };
    validate(&cfg).unwrap_or_else(|p| panic!("seed/fixture.toml:\n{}", p.join("\n")));
}

#[test]
fn seeding_is_idempotent_and_keeps_the_configured_ids() {
    let db = fresh_db();
    db.with(|c| seed::seed_if_empty(c, "2026-10-07")).unwrap();
    let data = db.with(|c| load_dataset(c)).unwrap();
    let w = seed::config();
    assert_eq!(data.versions.len(), w.program_versions.len());
    assert_eq!(data.diets.len(), w.diet_versions.len());
    assert_eq!(data.pools.len(), w.pattern_pools.len());
    assert_eq!(data.habits.len(), w.habits.len());
    assert_eq!(data.profile.as_ref().map(|p| (p.since.as_str(), p.target_weekly_gain)), Some(("2026-10-06", 0.3)));
    let latest = &data.versions[1].program;
    assert_eq!(latest, &seed::program::latest_program(w));
    let mon = latest.iter().find(|d| d.id == "mon").unwrap();
    let incline = mon.exercises.iter().find(|e| e.name == "Incline bench").unwrap();
    assert_eq!(incline.id, "mon-incline", "the renamed lift keeps its old id");
    for d in latest {
        let mut ids: Vec<&str> = d.exercises.iter().map(|e| e.id.as_str()).collect();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n, "unique keys on {}", d.id);
    }
    let sat = latest.iter().find(|d| d.id == "sat").unwrap();
    assert!(sat.exercises.iter().any(|e| e.name == "RDL" && e.pattern.as_deref() == Some("hinge")));
}

#[test]
fn program_edits_fork_a_version_dated_today() {
    let db = fresh_db();
    db.with(|c| {
        crate::modules::workouts::program::edit_today(c, "2026-10-06", |mut p| {
            p[0].exercises.remove(0);
            Ok(p)
        })
    })
    .unwrap();
    let versions = db.with(|c| program::load_versions(c)).unwrap();
    assert_eq!(versions.len(), 3);
    assert_eq!(versions[2].from, "2026-10-06");
    assert_eq!(versions[2].program[0].exercises.len() + 1, versions[1].program[0].exercises.len());
    // a second edit the same day updates that version instead of forking again
    db.with(|c| crate::modules::workouts::program::edit_today(c, "2026-10-06", Ok)).unwrap();
    assert_eq!(db.with(|c| program::load_versions(c)).unwrap().len(), 3);
}

#[test]
fn a_config_without_the_backup_habits_still_takes_their_logs() {
    let mut c = crate::modules::test_conn();
    let none = crate::core::personal::Workouts::default();
    seed::seed_from(&mut c, "2026-10-06", &none).unwrap();
    seed::ensure_backup_habits_from(&c, &none).unwrap();
    logs::put_habit(&c, seed::HABIT_CREATINE, "2026-10-06", Some(HabitStatus::Done)).unwrap();
    logs::put_habit(&c, seed::HABIT_INCLINE, "2026-10-06", Some(HabitStatus::Skipped)).unwrap();
}
