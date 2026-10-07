//! In-memory domain model. The database is normalised; commands load a
//! `Dataset` (small: one person's log) and run the pure `calc` functions on it,
//! which mirror progress's `lib/selectors.ts` one for one.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum LoadMode {
    Weighted,
    Bw,
    BwPlus,
}

impl LoadMode {
    pub fn as_str(self) -> &'static str {
        match self {
            LoadMode::Weighted => "weighted",
            LoadMode::Bw => "bw",
            LoadMode::BwPlus => "bw_plus",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "weighted" => Some(LoadMode::Weighted),
            "bw" => Some(LoadMode::Bw),
            "bw_plus" => Some(LoadMode::BwPlus),
            _ => None,
        }
    }

    /// progress encoded the mode as two flags: `bodyweight` and `added`.
    pub fn from_flags(bodyweight: bool, added: bool) -> Self {
        match (bodyweight, added) {
            (false, _) => LoadMode::Weighted,
            (true, false) => LoadMode::Bw,
            (true, true) => LoadMode::BwPlus,
        }
    }

    pub fn is_bodyweight(self) -> bool {
        self != LoadMode::Weighted
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Exercise {
    /// Stable exercise key, e.g. "mon-incline".
    pub id: String,
    pub name: String,
    pub sets: i64,
    pub rep_low: i64,
    pub rep_high: i64,
    pub mode: LoadMode,
    pub muscle: Option<String>,
    pub pattern: Option<String>,
    pub note: Option<String>,
    #[serde(default)]
    pub variants: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WorkoutDay {
    pub id: String,
    /// 0 = Sunday … 6 = Saturday
    pub dow: u32,
    pub title: String,
    pub tag: String,
    pub exercises: Vec<Exercise>,
}

impl WorkoutDay {
    pub fn rest() -> Self {
        WorkoutDay {
            id: "sun".into(),
            dow: 0,
            title: "Full rest".into(),
            tag: "Recovery".into(),
            exercises: vec![],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ProgramVersion {
    pub from: String,
    pub program: Vec<WorkoutDay>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Meal {
    pub id: String,
    pub name: String,
    pub time: String,
    pub components: Vec<String>,
    pub calories: f64,
    pub protein: f64,
    #[serde(default)]
    pub snack: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DietVersion {
    pub from: String,
    #[serde(default)]
    pub label: String,
    pub meals: Vec<Meal>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FoodEntry {
    pub id: String,
    pub name: String,
    pub protein: f64,
    pub calories: f64,
}

/// One logged set. `None` = not entered yet (progress used "").
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SetEntry {
    pub weight: Option<f64>,
    pub reps: Option<i64>,
    #[serde(default)]
    pub skipped: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", tag = "status")]
pub enum MealState {
    Eaten,
    Skipped,
    Alt { alt: FoodEntry },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum HabitStatus {
    Done,
    Skipped,
}

impl HabitStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            HabitStatus::Done => "done",
            HabitStatus::Skipped => "skipped",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "done" => Some(HabitStatus::Done),
            "skipped" => Some(HabitStatus::Skipped),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DayLog {
    pub date: String,
    /// exercise key → sets by index (gaps are empty entries)
    pub sets: HashMap<String, Vec<SetEntry>>,
    pub skipped: HashSet<String>,
    pub ex_notes: HashMap<String, String>,
    pub variant: HashMap<String, String>,
    pub swaps: HashMap<String, String>,
    pub meals: HashMap<String, MealState>,
    pub extras: Vec<FoodEntry>,
    pub vacation: bool,
    pub notes: String,
    pub sleep: String,
    pub habits: HashMap<String, HabitStatus>,
}

impl DayLog {
    pub fn empty(date: &str) -> Self {
        DayLog { date: date.to_string(), ..Default::default() }
    }

    pub fn sets_of(&self, key: &str) -> &[SetEntry] {
        self.sets.get(key).map(|v| v.as_slice()).unwrap_or(&[])
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WeightEntry {
    pub date: String,
    pub kg: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PersistSwap {
    pub name: String,
    pub from: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PatternPool {
    pub id: String,
    pub label: String,
    pub pool: Vec<String>,
    pub step: f64,
    pub pinned: bool,
}

/// Open-ended training profile: when training started (informational, and the
/// earliest date history and the rolling stats look at) plus the weekly
/// bodyweight-gain target. Stored in the legacy `workouts_block` table.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TrainingProfile {
    pub since: String,
    pub target_weekly_gain: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Habit {
    pub id: String,
    pub name: String,
    pub detail: String,
    /// "daily" or "training" (only on days with a scheduled lift)
    pub schedule: String,
    pub position: i64,
    pub archived: bool,
}

/// Everything the calculators need, loaded in one pass.
#[derive(Clone, Debug, Default)]
pub struct Dataset {
    /// sorted ascending by `from`; never empty once seeded
    pub versions: Vec<ProgramVersion>,
    /// sorted ascending by `from`
    pub diets: Vec<DietVersion>,
    pub pools: Vec<PatternPool>,
    pub logs: BTreeMap<String, DayLog>,
    /// sorted ascending by date
    pub weights: Vec<WeightEntry>,
    pub swaps: HashMap<String, PersistSwap>,
    pub profile: Option<TrainingProfile>,
    pub habits: Vec<Habit>,
    pub autofill: bool,
}

/// Weekly gain target used before the user sets one (progress default).
pub const DEFAULT_WEEKLY_GAIN: f64 = 0.35;
/// Value written to the unused legacy `workouts_block.days` column (NOT NULL)
/// and to the progress block-length setting in exports, for round-trips only.
pub const LEGACY_BLOCK_DAYS: i64 = 55;
