//! Export: progress-compatible AppData JSON (round-trips through the importer)
//! and CSVs of sets and bodyweight.

use serde_json::{json, Map, Value};

use crate::modules::workouts::calc::gain::training_profile;
use crate::modules::workouts::calc::num_str;
use crate::modules::workouts::calc::program::effective_program;
use crate::modules::workouts::model::{
    Dataset, DayLog, Exercise, FoodEntry, HabitStatus, LoadMode, MealState, WorkoutDay, LEGACY_BLOCK_DAYS,
};
use crate::modules::workouts::seed::{HABIT_CREATINE, HABIT_INCLINE};

fn exercise_json(e: &Exercise) -> Value {
    let mut o = Map::new();
    o.insert("id".into(), json!(e.id));
    o.insert("name".into(), json!(e.name));
    o.insert("sets".into(), json!(e.sets));
    o.insert("repLow".into(), json!(e.rep_low));
    o.insert("repHigh".into(), json!(e.rep_high));
    if e.mode != LoadMode::Weighted {
        o.insert("bodyweight".into(), json!(true));
    }
    if e.mode == LoadMode::BwPlus {
        o.insert("added".into(), json!(true));
    }
    if !e.variants.is_empty() {
        o.insert("variants".into(), json!(e.variants));
    }
    for (k, v) in [("muscle", &e.muscle), ("pattern", &e.pattern), ("note", &e.note)] {
        if let Some(v) = v {
            o.insert(k.into(), json!(v));
        }
    }
    Value::Object(o)
}

fn program_json(p: &[WorkoutDay]) -> Value {
    Value::Array(
        p.iter()
            .map(|d| {
                json!({
                    "id": d.id, "dow": d.dow, "title": d.title, "tag": d.tag,
                    "exercises": d.exercises.iter().map(exercise_json).collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

fn food_json(f: &FoodEntry) -> Value {
    json!({ "id": f.id, "name": f.name, "protein": f.protein, "calories": f.calories })
}

fn opt_str(x: Option<f64>) -> String {
    x.map(num_str).unwrap_or_default()
}

fn log_json(log: &DayLog) -> Value {
    let mut sets = Map::new();
    for (k, arr) in &log.sets {
        let list: Vec<Value> = arr
            .iter()
            .map(|s| {
                let mut o = json!({ "weight": opt_str(s.weight), "reps": opt_str(s.reps.map(|r| r as f64)) });
                if s.skipped {
                    o["skipped"] = json!(true);
                }
                o
            })
            .collect();
        sets.insert(k.clone(), Value::Array(list));
    }
    let mut skipped: Map<String, Value> = log.skipped.iter().map(|k| (k.clone(), json!(true))).collect();
    let incline = log.habits.get(HABIT_INCLINE);
    if incline == Some(&HabitStatus::Skipped) {
        skipped.insert("cardio".into(), json!(true));
    }
    let (mut meals, mut meal_skipped, mut meal_alt) = (Map::new(), Map::new(), Map::new());
    for (k, s) in &log.meals {
        match s {
            MealState::Eaten => {
                meals.insert(k.clone(), json!(true));
            }
            MealState::Skipped => {
                meal_skipped.insert(k.clone(), json!(true));
            }
            MealState::Alt { alt } => {
                meal_alt.insert(k.clone(), food_json(alt));
            }
        }
    }
    let strmap = |m: &std::collections::HashMap<String, String>| -> Map<String, Value> {
        m.iter().map(|(k, v)| (k.clone(), json!(v))).collect()
    };
    json!({
        "date": log.date,
        "sets": sets,
        "skipped": skipped,
        "exNotes": strmap(&log.ex_notes),
        "variant": strmap(&log.variant),
        "swaps": strmap(&log.swaps),
        "meals": meals,
        "mealSkipped": meal_skipped,
        "mealAlt": meal_alt,
        "extras": log.extras.iter().map(food_json).collect::<Vec<_>>(),
        "creatine": log.habits.get(HABIT_CREATINE) == Some(&HabitStatus::Done),
        "vacation": log.vacation,
        "cardio": incline == Some(&HabitStatus::Done),
        "sleep": log.sleep,
        "notes": log.notes,
    })
}

/// progress AppData (version 1) for the whole dataset.
pub fn to_app_data(data: &Dataset, saved: &[FoodEntry], today: &str, now: &str) -> Value {
    let p = training_profile(data, today);
    let logs: Map<String, Value> = data.logs.iter().map(|(d, l)| (d.clone(), log_json(l))).collect();
    let swaps: Map<String, Value> = data
        .swaps
        .iter()
        .map(|(k, s)| (k.clone(), json!({ "name": s.name, "from": s.from })))
        .collect();
    json!({
        "version": 1,
        "logs": logs,
        "weights": data.weights.iter().map(|w| json!({ "date": w.date, "kg": w.kg })).collect::<Vec<_>>(),
        "settings": {
            // progress compatibility: "training since" goes out as startDate and
            // programDays carries a fixed legacy value the importer ignores
            "startDate": p.since,
            "programDays": LEGACY_BLOCK_DAYS,
            "targetWeeklyGain": p.target_weekly_gain,
            "exerciseSwaps": swaps,
            "savedFoods": saved.iter().map(food_json).collect::<Vec<_>>(),
            "autofill": data.autofill,
        },
        "programVersions": data.versions.iter()
            .map(|v| json!({ "from": v.from, "program": program_json(&v.program) }))
            .collect::<Vec<_>>(),
        "updatedAt": now,
    })
}

fn csv_field(s: &str) -> String {
    let needs = s.contains([',', '"', '\n', '\r']) || s.starts_with(['=', '+', '-', '@']);
    let s = if s.starts_with(['=', '+', '-', '@']) { format!("'{s}") } else { s.to_string() };
    if needs {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

/// date,exercise_key,exercise,set,weight_kg,reps,skipped — names resolved per date.
pub fn sets_csv(data: &Dataset) -> String {
    let mut out = String::from("date,exercise_key,exercise,set,weight_kg,reps,skipped\n");
    for (date, log) in &data.logs {
        let program = effective_program(data, date);
        let mut keys: Vec<&String> = log.sets.keys().collect();
        keys.sort();
        for key in keys {
            let name = program
                .iter()
                .flat_map(|d| d.exercises.iter())
                .find(|e| &e.id == key)
                .map(|e| log.swaps.get(key).or(log.variant.get(key)).cloned().unwrap_or(e.name.clone()))
                .unwrap_or_else(|| key.clone());
            for (i, s) in log.sets_of(key).iter().enumerate() {
                if s.weight.is_none() && s.reps.is_none() && !s.skipped {
                    continue;
                }
                out.push_str(&format!(
                    "{date},{},{},{},{},{},{}\n",
                    csv_field(key),
                    csv_field(&name),
                    i + 1,
                    opt_str(s.weight),
                    opt_str(s.reps.map(|r| r as f64)),
                    s.skipped
                ));
            }
        }
    }
    out
}

pub fn bodyweight_csv(data: &Dataset) -> String {
    let mut out = String::from("date,kg\n");
    for w in &data.weights {
        out.push_str(&format!("{},{}\n", w.date, num_str(w.kg)));
    }
    out
}
