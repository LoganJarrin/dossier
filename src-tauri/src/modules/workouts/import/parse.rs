//! Lenient parser for progress's AppData JSON (backup file or Neon `app_state.data`).
//! Handles legacy `program`, missing `programVersions`, string or number set
//! values, `skipped.cardio`, `mealAlt`/`mealSkipped` and stray shapes, collecting
//! warnings instead of failing.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::modules::workouts::calc::dates::is_valid;
use crate::modules::workouts::model::{
    DayLog, Exercise, FoodEntry, HabitStatus, LoadMode, MealState, PersistSwap, ProgramVersion,
    SetEntry, WeightEntry, WorkoutDay, DEFAULT_WEEKLY_GAIN,
};
use crate::modules::workouts::seed::program::{first_program, EPOCH};
use crate::modules::workouts::seed::{self, HABIT_CREATINE, HABIT_INCLINE};

/// progress `settings.startDate` / `targetWeeklyGain`. Its `programDays` is
/// accepted but ignored: training is open-ended here.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ImportedProfile {
    pub since: String,
    pub target_weekly_gain: f64,
}

#[derive(Debug, Default)]
pub struct Imported {
    pub versions: Vec<ProgramVersion>,
    pub logs: BTreeMap<String, DayLog>,
    pub weights: Vec<WeightEntry>,
    pub swaps: Vec<(String, PersistSwap)>,
    pub saved_foods: Vec<FoodEntry>,
    pub profile: Option<ImportedProfile>,
    pub autofill: Option<bool>,
    pub warnings: Vec<String>,
}

const MAX_WARNINGS: usize = 200;

impl Imported {
    fn warn(&mut self, w: String) {
        if self.warnings.len() < MAX_WARNINGS {
            self.warnings.push(w);
        } else if self.warnings.len() == MAX_WARNINGS {
            self.warnings.push("…more warnings omitted.".into());
        }
    }
}

/// Number from a JSON number or numeric string ("62.5", "62,5"); "" → None.
pub fn num(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64().filter(|x| x.is_finite()),
        Value::String(s) => {
            let t = s.trim().replace(',', ".");
            if t.is_empty() {
                None
            } else {
                t.parse::<f64>().ok().filter(|x| x.is_finite())
            }
        }
        _ => None,
    }
}

fn is_blank(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.trim().is_empty(),
        _ => false,
    }
}

fn text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn truthy(v: Option<&Value>) -> bool {
    matches!(v, Some(Value::Bool(true)))
}

fn obj(v: Option<&Value>) -> Option<&Map<String, Value>> {
    v.and_then(Value::as_object)
}

fn parse_exercise(out: &mut Imported, day_id: &str, n: usize, v: &Value) -> Option<Exercise> {
    let o = v.as_object()?;
    let mut id = text(o.get("id"));
    if id.is_empty() {
        id = format!("{day_id}-imp{n}");
        out.warn(format!("{day_id}: exercise #{} had no id; using {id}.", n + 1));
    }
    let raw_sets = num(o.get("sets")).unwrap_or(3.0).round() as i64;
    let sets = raw_sets.clamp(1, 20);
    if sets != raw_sets {
        out.warn(format!("{id}: sets {raw_sets} clamped to {sets}."));
    }
    let rep_low = num(o.get("repLow")).unwrap_or(0.0).round().max(0.0) as i64;
    let rep_high = num(o.get("repHigh")).unwrap_or(rep_low as f64).round().max(0.0) as i64;
    let opt = |k: &str| Some(text(o.get(k))).filter(|s| !s.is_empty());
    let variants = o
        .get("variants")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    Some(Exercise {
        name: Some(text(o.get("name"))).filter(|s| !s.is_empty()).unwrap_or_else(|| id.clone()),
        id,
        sets,
        rep_low,
        rep_high,
        mode: LoadMode::from_flags(truthy(o.get("bodyweight")), truthy(o.get("added"))),
        muscle: opt("muscle"),
        pattern: opt("pattern"),
        note: opt("note"),
        variants,
    })
}

fn parse_program(out: &mut Imported, v: &Value) -> Vec<WorkoutDay> {
    let Some(days) = v.as_array() else { return vec![] };
    let mut program = Vec::new();
    for d in days {
        let Some(o) = d.as_object() else { continue };
        let id = text(o.get("id"));
        let dow = num(o.get("dow")).map(|x| x as i64).unwrap_or(-1);
        if id.is_empty() || !(0..=6).contains(&dow) {
            out.warn(format!("Skipped a program day with id '{id}' and weekday {dow}."));
            continue;
        }
        let exercises = o
            .get("exercises")
            .and_then(Value::as_array)
            .map(|a| a.iter().enumerate().filter_map(|(i, e)| parse_exercise(out, &id, i, e)).collect())
            .unwrap_or_default();
        program.push(WorkoutDay {
            dow: dow as u32,
            title: text(o.get("title")),
            tag: text(o.get("tag")),
            id,
            exercises,
        });
    }
    program
}

fn parse_versions(out: &mut Imported, root: &Map<String, Value>) {
    let mut versions: Vec<ProgramVersion> = Vec::new();
    if let Some(arr) = root.get("programVersions").and_then(Value::as_array) {
        for v in arr {
            let from = text(v.get("from"));
            if !is_valid(&from) {
                out.warn(format!("Skipped a program version with an invalid date '{from}'."));
                continue;
            }
            let program = parse_program(out, v.get("program").unwrap_or(&Value::Null));
            versions.retain(|x| x.from != from);
            versions.push(ProgramVersion { from, program });
        }
    }
    if versions.is_empty() {
        if let Some(p) = root.get("program").filter(|p| p.is_array()) {
            out.warn("Legacy single `program` migrated to a version effective from 2000-01-01.".into());
            let program = parse_program(out, p);
            versions.push(ProgramVersion { from: EPOCH.into(), program });
        } else {
            out.warn("No program in the file; using the configured first split.".into());
            versions.push(ProgramVersion { from: EPOCH.into(), program: first_program(seed::config()) });
        }
    }
    versions.sort_by(|a, b| a.from.cmp(&b.from));
    out.versions = versions;
}

fn parse_set(out: &mut Imported, date: &str, key: &str, v: &Value) -> SetEntry {
    let weight = match num(v.get("weight")) {
        Some(x) if x >= 0.0 => Some(x),
        Some(x) => {
            out.warn(format!("{date} {key}: negative weight {x} dropped."));
            None
        }
        None if !is_blank(v.get("weight")) => {
            out.warn(format!("{date} {key}: unreadable weight dropped."));
            None
        }
        None => None,
    };
    let reps = match num(v.get("reps")) {
        Some(x) if (0.0..=1000.0).contains(&x) => {
            if x.fract() != 0.0 {
                out.warn(format!("{date} {key}: {x} reps rounded."));
            }
            Some(x.round() as i64)
        }
        Some(x) => {
            out.warn(format!("{date} {key}: {x} reps out of range, dropped."));
            None
        }
        None if !is_blank(v.get("reps")) => {
            out.warn(format!("{date} {key}: unreadable reps dropped."));
            None
        }
        None => None,
    };
    SetEntry { weight, reps, skipped: truthy(v.get("skipped")) }
}

fn food(v: &Value, fallback_id: String) -> Option<FoodEntry> {
    let o = v.as_object()?;
    let id = Some(text(o.get("id"))).filter(|s| !s.is_empty()).unwrap_or(fallback_id);
    Some(FoodEntry {
        id,
        name: text(o.get("name")),
        protein: num(o.get("protein")).unwrap_or(0.0),
        calories: num(o.get("calories")).unwrap_or(0.0),
    })
}

fn string_map(o: Option<&Map<String, Value>>) -> Vec<(String, String)> {
    o.map(|m| {
        m.iter()
            .filter_map(|(k, v)| v.as_str().filter(|s| !s.is_empty()).map(|s| (k.clone(), s.to_string())))
            .collect()
    })
    .unwrap_or_default()
}

fn parse_log(out: &mut Imported, date: &str, v: &Value) -> DayLog {
    let mut log = DayLog::empty(date);
    let o = v.as_object().cloned().unwrap_or_default();
    if let Some(sets) = obj(o.get("sets")) {
        for (key, arr) in sets {
            let Some(arr) = arr.as_array() else { continue };
            let entries: Vec<SetEntry> = arr.iter().map(|s| parse_set(out, date, key, s)).collect();
            if entries.iter().any(|s| s.weight.is_some() || s.reps.is_some() || s.skipped) {
                log.sets.insert(key.clone(), entries);
            }
        }
    }
    let skipped = obj(o.get("skipped")).cloned().unwrap_or_default();
    for (k, val) in &skipped {
        if k != "cardio" && truthy(Some(val)) {
            log.skipped.insert(k.clone());
        }
    }
    log.ex_notes = string_map(obj(o.get("exNotes"))).into_iter().collect();
    log.variant = string_map(obj(o.get("variant"))).into_iter().collect();
    log.swaps = string_map(obj(o.get("swaps"))).into_iter().collect();

    let eaten = obj(o.get("meals")).cloned().unwrap_or_default();
    let meal_skipped = obj(o.get("mealSkipped")).cloned().unwrap_or_default();
    let alts = obj(o.get("mealAlt")).cloned().unwrap_or_default();
    let mut keys: Vec<&String> = eaten.keys().chain(meal_skipped.keys()).chain(alts.keys()).collect();
    keys.sort();
    keys.dedup();
    for k in keys {
        // mealTotals precedence: skipped ▸ alternative ▸ eaten
        let state = if truthy(meal_skipped.get(k)) {
            Some(MealState::Skipped)
        } else if let Some(alt) = alts.get(k).and_then(|a| food(a, k.clone())) {
            Some(MealState::Alt { alt })
        } else if truthy(eaten.get(k)) {
            Some(MealState::Eaten)
        } else {
            None
        };
        if let Some(s) = state {
            log.meals.insert(k.clone(), s);
        }
    }
    if let Some(arr) = o.get("extras").and_then(Value::as_array) {
        for (i, f) in arr.iter().enumerate() {
            if let Some(f) = food(f, format!("imp-{date}-{i}")) {
                log.extras.push(f);
            }
        }
    }
    if truthy(o.get("creatine")) {
        log.habits.insert(HABIT_CREATINE.into(), HabitStatus::Done);
    }
    if truthy(o.get("cardio")) {
        log.habits.insert(HABIT_INCLINE.into(), HabitStatus::Done);
    } else if truthy(skipped.get("cardio")) {
        log.habits.insert(HABIT_INCLINE.into(), HabitStatus::Skipped);
    }
    log.vacation = truthy(o.get("vacation"));
    log.notes = text(o.get("notes"));
    log.sleep = text(o.get("sleep"));
    log
}

fn parse_settings(out: &mut Imported, s: &Map<String, Value>) {
    let start = text(s.get("startDate"));
    if is_valid(&start) {
        // programDays (the old fixed block length) is deliberately not read
        let target = num(s.get("targetWeeklyGain")).unwrap_or(DEFAULT_WEEKLY_GAIN);
        out.profile = Some(ImportedProfile { since: start, target_weekly_gain: target });
    }
    if let Some(sw) = obj(s.get("exerciseSwaps")) {
        for (k, v) in sw {
            let name = text(v.get("name"));
            let from = text(v.get("from"));
            if !name.trim().is_empty() && is_valid(&from) {
                out.swaps.push((k.clone(), PersistSwap { name: name.trim().into(), from }));
            }
        }
    }
    if let Some(arr) = s.get("savedFoods").and_then(Value::as_array) {
        for (i, f) in arr.iter().enumerate() {
            if let Some(f) = food(f, format!("s_imp_{i}")).filter(|f| !f.name.trim().is_empty()) {
                let dup = out.saved_foods.iter().any(|x| x.name.eq_ignore_ascii_case(&f.name));
                if !dup {
                    out.saved_foods.push(f);
                }
            }
        }
    }
    out.autofill = s.get("autofill").and_then(Value::as_bool);
}

/// Parse an AppData document. Accepts the bare object or `{ data: AppData }`.
pub fn parse_app_data(v: &Value) -> Result<Imported, String> {
    let root = match v.as_object() {
        Some(o) if !o.contains_key("logs") && o.get("data").is_some_and(Value::is_object) => {
            o["data"].as_object().cloned().unwrap_or_default()
        }
        Some(o) => o.clone(),
        None => return Err("The file is not a training backup (expected a JSON object).".into()),
    };
    if !root.get("logs").is_some_and(Value::is_object) || !root.get("weights").is_some_and(Value::is_array) {
        return Err("The file is not a training backup (missing logs or weights).".into());
    }
    let mut out = Imported::default();
    parse_versions(&mut out, &root);
    for (date, log) in root["logs"].as_object().into_iter().flatten() {
        if !is_valid(date) {
            out.warn(format!("Skipped a log with an invalid date '{date}'."));
            continue;
        }
        let parsed = parse_log(&mut out, date, log);
        out.logs.insert(date.clone(), parsed);
    }
    let mut weights: BTreeMap<String, f64> = BTreeMap::new();
    for w in root["weights"].as_array().into_iter().flatten() {
        let date = text(w.get("date"));
        match num(w.get("kg")) {
            Some(kg) if is_valid(&date) && kg > 0.0 && kg < 500.0 => {
                weights.insert(date, kg);
            }
            _ => out.warn(format!("Skipped a bodyweight entry on '{date}'.")),
        }
    }
    out.weights = weights.into_iter().map(|(date, kg)| WeightEntry { date, kg }).collect();
    if let Some(s) = obj(root.get("settings")).cloned() {
        parse_settings(&mut out, &s);
    }
    Ok(out)
}
