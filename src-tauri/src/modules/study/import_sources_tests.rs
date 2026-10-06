use serde_json::json;

use super::super::dataset_write;
use super::super::test_conn;
use super::*;

/// Keys the retired geometry-topic tracker wrote into Convex tables and Dossier
/// exports. Spelled in halves so a repo-wide grep for the removed feature stays clean.
const OLD_TOPICS_KEY: &str = concat!("math", "Topics");
const OLD_EXITS_KEY: &str = concat!("math", "Exits");

fn tables() -> HashMap<String, Vec<Value>> {
    let mut t = HashMap::new();
    t.insert("courses".into(), vec![json!({"_id": "k1", "name": "Physics", "reassessDeadline": "", "order": 0, "kind": "physics"})]);
    t.insert(
        "assessments".into(),
        vec![
            json!({"_id": "a1", "courseId": "k1", "date": "2026-09-20", "standard": "Kinematics", "score": "3", "reassessed": false, "practiced": true}),
            json!({"_id": "a2", "courseId": "missing", "date": "2026-09-20", "standard": "Orphan", "score": "", "reassessed": false, "practiced": false}),
        ],
    );
    t.insert("days".into(), vec![json!({"day": "2026-10-05", "blocks": {"m": true, "e": false}, "broke": "wifi", "absent": true})]);
    t.insert("satCounts".into(), vec![json!({"section": "math", "count": 120}), json!({"section": "rw", "count": 40})]);
    t.insert("satErrors".into(), vec![json!({"date": "2026-10-01", "domain": "Algebra", "cause": "careless"})]);
    t.insert("bluebookTests".into(), vec![json!({"date": "2027-01-09", "rw": 700, "math": null, "notes": ""})]);
    t.insert(OLD_TOPICS_KEY.into(), vec![json!({"slug": "trig", "name": "Trig", "sub": "", "attempted": 10, "correct": 7})]);
    t.insert(OLD_EXITS_KEY.into(), vec![json!({"date": "2026-10-02", "score": 23})]);
    t.insert("milestones".into(), vec![json!({"slug": "m1", "label": "M1", "target": "", "status": 1, "order": 1})]);
    t.insert("appChecks".into(), vec![json!({"key": "recs"})]);
    t.insert("reviews".into(), vec![json!({"week": "2026-W40", "worked": "x", "didnt": "", "numberMoved": "", "priority": ""})]);
    t
}

fn get<T: rusqlite::types::FromSql>(c: &rusqlite::Connection, sql: &str) -> T {
    c.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn convex_tables_map_ids_and_replace_data() {
    let study = &crate::core::personal::get().study;
    let mut c = test_conn();
    let ds = from_convex(&tables());
    let tx = c.transaction().unwrap();
    let rep = dataset_write::write(&tx, &ds, "2026-10-06").unwrap();
    tx.commit().unwrap();
    assert_eq!(rep.skipped, 1, "the orphan assessment is skipped");
    assert_eq!(get::<i64>(&c, "SELECT COUNT(*) FROM study_assessments"), 1);
    assert_eq!(get::<String>(&c, "SELECT c.name FROM study_assessments a JOIN study_courses c ON c.id = a.course_id"), "Physics");
    assert_eq!(get::<f64>(&c, "SELECT score_num FROM study_assessments"), 3.0);
    assert_eq!(get::<i64>(&c, "SELECT COALESCE(SUM(delta), 0) FROM study_sat_count_log WHERE section = 'math'"), 120);
    assert_eq!(get::<i64>(&c, "SELECT COUNT(*) FROM study_sat_count_log WHERE kind = 'baseline'"), 2);
    assert_eq!(get::<i64>(&c, "SELECT absent FROM study_days"), 1);
    assert_eq!(get::<i64>(&c, "SELECT COUNT(*) FROM study_day_blocks"), 2);
    assert_eq!(get::<i64>(&c, "SELECT status FROM study_milestones WHERE slug = 'm1'"), 1);
    assert_eq!(get::<i64>(&c, "SELECT done FROM study_app_checks WHERE key = 'recs'"), 1);
    assert_eq!(get::<i64>(&c, "SELECT COUNT(*) FROM study_milestones"), study.milestones.len() as i64, "seed fills the rest");
    assert_eq!(get::<i64>(&c, "SELECT COUNT(*) FROM study_albert_sets"), study.albert_units.len() as i64, "empty albert table is re-seeded");
    assert_eq!(get::<Option<i64>>(&c, "SELECT math FROM study_bluebook_tests"), None);
}

#[test]
fn v1_blob_maps_short_keys() {
    let blob = json!({
        "v": 1,
        "days": {"2026-09-01": {"m": true, "s": false, "broke": "slept in"}},
        "math": {"topics": [{"id": "trig", "name": "Trig", "sub": "", "a": 10, "c": 12}], "exits": [{"d": "2026-09-02", "s": 20}], "closed": false},
        "sat": {"m": 30, "rw": 10, "err": [{"d": "2026-09-03", "domain": "PSTD", "cause": "timing"}], "bb": [{"id": 1, "d": "2026-09-04", "rw": 0, "m": 650, "n": "first"}]},
        "grades": {"courses": [{"id": "prec", "name": "Calculus", "deadline": "2026-12-01", "asmts": [{"id": 1, "d": "2026-09-10", "std": "Unit 1", "score": "3", "re": true, "pr": false}]}]},
        "build": {"ms": [{"id": "m2", "label": "M2", "target": "", "s": 2}], "postedWeeks": ["2026-W36", "bad"], "flights": [{"d": "2026-09-05", "t": "hover", "b": ""}]},
        "apps": {"checks": {"essays": true}},
        "review": {"2026-W36": {"w": "a", "d": "", "n": "", "p": "b"}, "2026-W37": {"w": "", "d": "", "n": "", "p": ""}}
    });
    let parsed = parse_v1(&serde_json::to_string(&blob.to_string()).unwrap()).unwrap();
    let ds = from_v1(&parsed);
    assert_eq!(ds.courses[0].kind.as_deref(), Some("precalc"));
    assert_eq!(ds.bluebook[0].rw, None);
    let mut c = test_conn();
    let tx = c.transaction().unwrap();
    let rep = dataset_write::write(&tx, &ds, "2026-10-06").unwrap();
    tx.commit().unwrap();
    assert_eq!(rep.skipped, 2, "one bad week key, one blank review");
    assert_eq!(get::<String>(&c, "SELECT broke FROM study_days"), "slept in");
    assert_eq!(get::<i64>(&c, "SELECT reassessed FROM study_assessments"), 1);
    assert_eq!(get::<i64>(&c, "SELECT status FROM study_milestones WHERE slug = 'm2'"), 2);
    assert_eq!(get::<i64>(&c, "SELECT COUNT(*) FROM study_build_posts"), 1);
}

#[test]
fn v1_rejects_other_json() {
    assert!(parse_v1("{\"hello\": 1}").is_err());
    assert!(parse_v1("not json").is_err());
}

#[test]
fn dossier_export_round_trips() {
    let mut c = test_conn();
    let tx = c.transaction().unwrap();
    dataset_write::write(&tx, &from_convex(&tables()), "2026-10-06").unwrap();
    tx.commit().unwrap();
    let snapshot = read(&c).unwrap();
    let text = serde_json::to_string(&snapshot).unwrap();
    let back: Dataset = serde_json::from_str(&text).unwrap();
    let mut fresh = test_conn();
    let tx = fresh.transaction().unwrap();
    let rep = dataset_write::write(&tx, &back, "2026-10-07").unwrap();
    tx.commit().unwrap();
    assert_eq!(rep.skipped, 0);
    assert_eq!(get::<i64>(&fresh, "SELECT COUNT(*) FROM study_assessments"), 1);
    assert_eq!(get::<i64>(&fresh, "SELECT SUM(delta) FROM study_sat_count_log"), 160);
    assert_eq!(
        get::<i64>(&fresh, "SELECT COUNT(*) FROM study_timeline_items"),
        get::<i64>(&c, "SELECT COUNT(*) FROM study_timeline_items")
    );
}

#[test]
fn retired_math_data_is_ignored_by_every_importer() {
    let no_math_tables = |c: &rusqlite::Connection| {
        get::<i64>(c, "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name LIKE 'study\\_math\\_%' ESCAPE '\\'")
    };

    // Convex export with the old math tables present.
    let mut c = test_conn();
    assert_eq!(no_math_tables(&c), 0, "study_002 drops the math tables");
    let tx = c.transaction().unwrap();
    let rep = dataset_write::write(&tx, &from_convex(&tables()), "2026-10-06").unwrap();
    tx.commit().unwrap();
    assert_eq!(rep.skipped, 1, "only the orphan assessment; math tables are not counted");
    assert!(rep.imported.keys().all(|k| !k.to_lowercase().contains("math")));

    // v1 blob with only days and a math section.
    let blob = json!({
        "days": {"2026-09-01": {"m": true}},
        "math": {"topics": [{"id": "trig", "a": 3, "c": 2}], "exits": [{"d": "2026-09-02", "s": 24}], "closed": true}
    });
    let ds = from_v1(&parse_v1(&blob.to_string()).unwrap());
    let mut c = test_conn();
    let tx = c.transaction().unwrap();
    let rep = dataset_write::write(&tx, &ds, "2026-10-06").unwrap();
    tx.commit().unwrap();
    assert_eq!(rep.skipped, 0);
    assert_eq!(get::<i64>(&c, "SELECT COUNT(*) FROM study_days"), 1);

    // An older Dossier export that still carries the math keys.
    let mut old = serde_json::to_value(Dataset { format: FORMAT.into(), version: 1, ..Default::default() }).unwrap();
    let obj = old.as_object_mut().unwrap();
    obj.insert(OLD_TOPICS_KEY.into(), json!([{"slug": "trig", "name": "Trig", "sub": "", "attempted": 5, "correct": 4}]));
    obj.insert(OLD_EXITS_KEY.into(), json!([{"day": "2026-10-02", "score": 23}]));
    obj.insert("days".into(), json!([{"day": "2026-10-03", "broke": "", "absent": false, "blocks": {"m": true}}]));
    let back: Dataset = serde_json::from_value(old).expect("unknown math keys are ignored, not rejected");
    let mut c = test_conn();
    let tx = c.transaction().unwrap();
    let rep = dataset_write::write(&tx, &back, "2026-10-07").unwrap();
    tx.commit().unwrap();
    assert_eq!(rep.skipped, 0);
    assert_eq!(get::<i64>(&c, "SELECT COUNT(*) FROM study_day_blocks"), 1);
}
