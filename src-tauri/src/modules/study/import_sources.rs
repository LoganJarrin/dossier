//! Converters from the two older stores into a [`Dataset`]:
//! - a Convex export ZIP (`npx convex export`): one `<table>/documents.jsonl` per table;
//! - the v1 prototype's localStorage blob.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use serde_json::Value;

use super::vocab::course_kind_of;
use super::dataset::*;
use crate::core::error::{AppError, AppResult};

const MAX_BYTES: u64 = 64 * 1024 * 1024;

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}
fn b(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}
fn n(v: &Value, k: &str) -> i64 {
    on(v, k).unwrap_or(0)
}
fn on(v: &Value, k: &str) -> Option<i64> {
    v.get(k).and_then(Value::as_f64).filter(|x| x.is_finite()).map(|x| x.round() as i64)
}

/// Read every `documents.jsonl` in a Convex export, keyed by table name.
pub fn read_convex_zip(path: &Path) -> AppResult<HashMap<String, Vec<Value>>> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(path)?)
        .map_err(|e| AppError::invalid(format!("could not open the zip: {e}")))?;
    let mut tables: HashMap<String, Vec<Value>> = HashMap::new();
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| AppError::invalid(format!("bad zip entry: {e}")))?;
        // zip 9 reports names it can't decode as errors; skip those entries.
        let Ok(name) = entry.name().map(|n| n.replace('\\', "/")) else { continue };
        let mut parts = name.rsplit('/');
        if parts.next() != Some("documents.jsonl") {
            continue;
        }
        let Some(table) = parts.next().map(str::to_string).filter(|t| !t.starts_with('_')) else { continue };
        let reader = BufReader::new(entry.take(MAX_BYTES));
        let docs = tables.entry(table).or_default();
        for line in reader.lines() {
            let line = line?;
            if !line.trim().is_empty() {
                docs.push(serde_json::from_str(&line)?);
            }
        }
    }
    if tables.is_empty() {
        return Err(AppError::invalid(
            "that zip has no Convex tables in it; it should come from `npx convex export --path <file>.zip`",
        ));
    }
    Ok(tables)
}

pub fn from_convex(tables: &HashMap<String, Vec<Value>>) -> Dataset {
    let t = |name: &str| tables.get(name).map(Vec::as_slice).unwrap_or(&[]);
    let mut ds = Dataset::default();
    ds.days = t("days")
        .iter()
        .map(|d| DayRec {
            day: s(d, "day"),
            broke: s(d, "broke"),
            absent: b(d, "absent"),
            blocks: d
                .get("blocks")
                .and_then(Value::as_object)
                .map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_bool()?))).collect())
                .unwrap_or_default(),
        })
        .collect();
    ds.calendar_events = t("calendarEvents")
        .iter()
        .map(|e| EventRec {
            day: s(e, "date"),
            start: s(e, "start"),
            end: s(e, "end"),
            title: s(e, "title"),
            kind: s(e, "kind"),
            class_name: s(e, "className"),
        })
        .collect();
    for c in t("satCounts") {
        match s(c, "section").as_str() {
            "math" => ds.sat_counts.math = n(c, "count"),
            "rw" => ds.sat_counts.rw = n(c, "count"),
            _ => {}
        }
    }
    ds.sat_errors = t("satErrors")
        .iter()
        .map(|e| ErrorRec { day: s(e, "date"), domain: s(e, "domain"), cause: s(e, "cause"), ..Default::default() })
        .collect();
    ds.bluebook = t("bluebookTests")
        .iter()
        .map(|x| BluebookRec { day: s(x, "date"), rw: on(x, "rw"), math: on(x, "math"), notes: s(x, "notes") })
        .collect();
    ds.courses = t("courses")
        .iter()
        .map(|c| CourseRec {
            key: s(c, "_id"),
            name: s(c, "name"),
            kind: Some(s(c, "kind")).filter(|k| !k.is_empty()),
            reassess_deadline: s(c, "reassessDeadline"),
            ord: n(c, "order"),
            archived: false,
        })
        .collect();
    ds.assessments = t("assessments")
        .iter()
        .map(|a| AssessmentRec {
            course_key: s(a, "courseId"),
            day: s(a, "date"),
            standard: s(a, "standard"),
            score: s(a, "score"),
            first_score: String::new(),
            reassessed: b(a, "reassessed"),
            practiced: b(a, "practiced"),
        })
        .collect();
    let mut albert: Vec<&Value> = t("albertSets").iter().collect();
    albert.sort_by_key(|a| n(a, "order"));
    ds.albert_sets = albert
        .into_iter()
        .map(|a| AlbertRec { unit: s(a, "unit"), before: b(a, "before"), after: b(a, "after"), ord: n(a, "order") })
        .collect();
    ds.physics_sheets = t("physicsSheets")
        .iter()
        .map(|p| SheetRec { week: s(p, "week"), done: b(p, "done"), miss_topics: s(p, "missTopics") })
        .collect();
    ds.milestones = t("milestones")
        .iter()
        .map(|m| MilestoneRec {
            slug: s(m, "slug"),
            label: s(m, "label"),
            target: s(m, "target"),
            status: n(m, "status"),
            status_changed_at: None,
        })
        .collect();
    ds.build_posts = t("buildPosts").iter().map(|p| s(p, "week")).collect();
    ds.flights = t("flights")
        .iter()
        .map(|f| FlightRec { day: s(f, "date"), tested: s(f, "tested"), broke: s(f, "broke") })
        .collect();
    ds.app_checks = t("appChecks").iter().map(|a| s(a, "key")).collect();
    ds.reviews = t("reviews")
        .iter()
        .map(|r| ReviewRec {
            week: s(r, "week"),
            worked: s(r, "worked"),
            didnt: s(r, "didnt"),
            number_moved: s(r, "numberMoved"),
            priority: s(r, "priority"),
        })
        .collect();
    ds
}

/// Parse the v1 blob: the JSON object itself, or that object as a JSON string
/// (what `copy(localStorage.getItem(key))` produces when quoted).
pub fn parse_v1(text: &str) -> AppResult<Value> {
    let v: Value = serde_json::from_str(text.trim())
        .map_err(|e| AppError::invalid(format!("that file is not the v1 JSON blob: {e}")))?;
    let v = match v {
        Value::String(inner) => serde_json::from_str(&inner)?,
        other => other,
    };
    if !v.is_object() || (v.get("days").is_none() && v.get("sat").is_none()) {
        return Err(AppError::invalid("that JSON does not look like the v1 tracker blob"));
    }
    Ok(v)
}

pub fn from_v1(v: &Value) -> Dataset {
    let obj = |p: &str| v.pointer(p).and_then(Value::as_object).cloned().unwrap_or_default();
    let arr = |p: &str| v.pointer(p).and_then(Value::as_array).cloned().unwrap_or_default();
    let mut ds = Dataset::default();
    ds.days = obj("/days")
        .iter()
        .map(|(day, rec)| DayRec {
            day: day.clone(),
            broke: s(rec, "broke"),
            absent: false,
            blocks: rec
                .as_object()
                .map(|m| m.iter().filter_map(|(k, x)| Some((k.clone(), x.as_bool()?))).collect::<BTreeMap<_, _>>())
                .unwrap_or_default(),
        })
        .collect();
    ds.sat_counts = SatCountsRec { math: v.pointer("/sat/m").and_then(Value::as_i64).unwrap_or(0), rw: v.pointer("/sat/rw").and_then(Value::as_i64).unwrap_or(0) };
    ds.sat_errors = arr("/sat/err")
        .iter()
        .map(|e| ErrorRec { day: s(e, "d"), domain: s(e, "domain"), cause: s(e, "cause"), ..Default::default() })
        .collect();
    // v1 stored a blank section as 0.
    let score = |x: &Value, k: &str| on(x, k).filter(|n| *n > 0);
    ds.bluebook = arr("/sat/bb")
        .iter()
        .map(|x| BluebookRec { day: s(x, "d"), rw: score(x, "rw"), math: score(x, "m"), notes: s(x, "n") })
        .collect();
    for (i, c) in arr("/grades/courses").iter().enumerate() {
        let key = s(c, "id");
        ds.courses.push(CourseRec {
            key: key.clone(),
            name: s(c, "name"),
            kind: course_kind_of(&s(c, "name")).map(str::to_string),
            reassess_deadline: s(c, "deadline"),
            ord: i as i64,
            archived: false,
        });
        for a in c.get("asmts").and_then(Value::as_array).into_iter().flatten() {
            ds.assessments.push(AssessmentRec {
                course_key: key.clone(),
                day: s(a, "d"),
                standard: s(a, "std"),
                score: a.get("score").map(|x| x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string())).unwrap_or_default(),
                first_score: String::new(),
                reassessed: b(a, "re"),
                practiced: b(a, "pr"),
            });
        }
    }
    ds.milestones = arr("/build/ms")
        .iter()
        .map(|m| MilestoneRec { slug: s(m, "id"), label: s(m, "label"), target: s(m, "target"), status: n(m, "s"), status_changed_at: None })
        .collect();
    ds.build_posts = arr("/build/postedWeeks").iter().filter_map(|w| w.as_str().map(str::to_string)).collect();
    ds.flights = arr("/build/flights")
        .iter()
        .map(|f| FlightRec { day: s(f, "d"), tested: s(f, "t"), broke: s(f, "b") })
        .collect();
    ds.app_checks = obj("/apps/checks").iter().filter(|(_, on)| on.as_bool() == Some(true)).map(|(k, _)| k.clone()).collect();
    ds.reviews = obj("/review")
        .iter()
        .map(|(week, r)| ReviewRec {
            week: week.clone(),
            worked: s(r, "w"),
            didnt: s(r, "d"),
            number_moved: s(r, "n"),
            priority: s(r, "p"),
        })
        .collect();
    ds
}

#[cfg(test)]
#[path = "import_sources_tests.rs"]
mod tests;
