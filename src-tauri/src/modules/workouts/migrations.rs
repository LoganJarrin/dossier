//! Append-only schema for the workouts module. Never edit a shipped migration;
//! add `workouts_NNN_*` instead.

use crate::core::db::Migration;

pub const MIGRATIONS: &[Migration] = &[Migration {
    name: "workouts_001_schema",
    sql: r#"
-- Date-versioned split. A version applies from `effective_from` until the next one.
CREATE TABLE workouts_program_version (
  id INTEGER PRIMARY KEY,
  effective_from TEXT NOT NULL UNIQUE,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TABLE workouts_program_day (
  id INTEGER PRIMARY KEY,
  version_id INTEGER NOT NULL REFERENCES workouts_program_version(id) ON DELETE CASCADE,
  day_key TEXT NOT NULL,
  dow INTEGER NOT NULL CHECK (dow BETWEEN 0 AND 6),
  title TEXT NOT NULL,
  tag TEXT NOT NULL DEFAULT '',
  position INTEGER NOT NULL,
  UNIQUE (version_id, day_key)
);
-- exercise_key is the stable id ("mon-incline") shared by every version and log row.
CREATE TABLE workouts_program_exercise (
  id INTEGER PRIMARY KEY,
  day_id INTEGER NOT NULL REFERENCES workouts_program_day(id) ON DELETE CASCADE,
  exercise_key TEXT NOT NULL,
  position INTEGER NOT NULL,
  name TEXT NOT NULL,
  sets INTEGER NOT NULL CHECK (sets BETWEEN 1 AND 20),
  rep_low INTEGER NOT NULL,
  rep_high INTEGER NOT NULL,
  load_mode TEXT NOT NULL DEFAULT 'weighted' CHECK (load_mode IN ('weighted','bw','bw_plus')),
  muscle TEXT,
  pattern TEXT,
  note TEXT,
  variants TEXT,               -- JSON array of strings, NULL when none
  UNIQUE (day_id, exercise_key)
);
CREATE INDEX workouts_program_exercise_key ON workouts_program_exercise(exercise_key);

-- Rotation pools per movement pattern.
CREATE TABLE workouts_pattern_pool (
  id TEXT PRIMARY KEY,
  label TEXT NOT NULL,
  step REAL NOT NULL,
  pinned INTEGER NOT NULL DEFAULT 0,
  position INTEGER NOT NULL
);
CREATE TABLE workouts_pattern_item (
  pool_id TEXT NOT NULL REFERENCES workouts_pattern_pool(id) ON DELETE CASCADE,
  position INTEGER NOT NULL,
  name TEXT NOT NULL,
  PRIMARY KEY (pool_id, position)
);
CREATE TABLE workouts_rotation (
  id INTEGER PRIMARY KEY,
  pattern_id TEXT NOT NULL,
  from_name TEXT NOT NULL,
  to_name TEXT NOT NULL,
  effective_from TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

-- Date-versioned diet plans.
CREATE TABLE workouts_diet_version (
  id INTEGER PRIMARY KEY,
  effective_from TEXT NOT NULL UNIQUE,
  label TEXT NOT NULL DEFAULT ''
);
CREATE TABLE workouts_diet_meal (
  id INTEGER PRIMARY KEY,
  version_id INTEGER NOT NULL REFERENCES workouts_diet_version(id) ON DELETE CASCADE,
  meal_key TEXT NOT NULL,
  position INTEGER NOT NULL,
  name TEXT NOT NULL,
  time_hint TEXT NOT NULL DEFAULT '',
  components TEXT NOT NULL DEFAULT '[]',   -- JSON array of strings
  calories REAL NOT NULL DEFAULT 0,
  protein REAL NOT NULL DEFAULT 0,
  snack INTEGER NOT NULL DEFAULT 0,
  UNIQUE (version_id, meal_key)
);

-- One row per calendar day that has day-level state.
CREATE TABLE workouts_day_log (
  date TEXT PRIMARY KEY,
  vacation INTEGER NOT NULL DEFAULT 0,
  notes TEXT NOT NULL DEFAULT '',
  sleep TEXT NOT NULL DEFAULT '',
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
-- Per-day exercise state: skip, note, chosen variant, per-day swap.
CREATE TABLE workouts_exercise_log (
  date TEXT NOT NULL,
  exercise_key TEXT NOT NULL,
  skipped INTEGER NOT NULL DEFAULT 0,
  note TEXT NOT NULL DEFAULT '',
  variant TEXT NOT NULL DEFAULT '',
  swap TEXT NOT NULL DEFAULT '',
  PRIMARY KEY (date, exercise_key)
);
-- One logged set. NULL weight/reps = not entered yet.
CREATE TABLE workouts_set_entry (
  date TEXT NOT NULL,
  exercise_key TEXT NOT NULL,
  idx INTEGER NOT NULL CHECK (idx BETWEEN 0 AND 49),
  weight REAL,
  reps INTEGER,
  skipped INTEGER NOT NULL DEFAULT 0,
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  PRIMARY KEY (date, exercise_key, idx)
);
CREATE INDEX workouts_set_entry_key ON workouts_set_entry(exercise_key, date);
-- Persistent swap: from `effective_from` onward the exercise shows as `name`.
CREATE TABLE workouts_exercise_swap (
  exercise_key TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  effective_from TEXT NOT NULL
);

CREATE TABLE workouts_meal_log (
  date TEXT NOT NULL,
  meal_key TEXT NOT NULL,
  status TEXT NOT NULL CHECK (status IN ('eaten','skipped','alt')),
  alt_name TEXT,
  alt_protein REAL,
  alt_calories REAL,
  PRIMARY KEY (date, meal_key)
);
CREATE TABLE workouts_food_entry (
  id TEXT PRIMARY KEY,
  date TEXT NOT NULL,
  name TEXT NOT NULL,
  protein REAL NOT NULL DEFAULT 0,
  calories REAL NOT NULL DEFAULT 0,
  position INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX workouts_food_entry_date ON workouts_food_entry(date);
CREATE TABLE workouts_saved_food (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL UNIQUE COLLATE NOCASE,
  protein REAL NOT NULL DEFAULT 0,
  calories REAL NOT NULL DEFAULT 0,
  position INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE workouts_bodyweight (
  date TEXT PRIMARY KEY,
  kg REAL NOT NULL CHECK (kg > 0 AND kg < 500)
);

-- Training blocks (progress had a single 55-day block in settings).
CREATE TABLE workouts_block (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL DEFAULT '',
  start_date TEXT NOT NULL,
  days INTEGER NOT NULL CHECK (days BETWEEN 1 AND 730),
  target_weekly_gain REAL NOT NULL DEFAULT 0.35,
  closed_at TEXT,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

-- Generic daily habits (creatine, incline treadmill, ...).
CREATE TABLE workouts_habit (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  detail TEXT NOT NULL DEFAULT '',
  schedule TEXT NOT NULL DEFAULT 'daily' CHECK (schedule IN ('daily','training')),
  position INTEGER NOT NULL DEFAULT 0,
  archived INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE workouts_habit_log (
  habit_id TEXT NOT NULL REFERENCES workouts_habit(id) ON DELETE CASCADE,
  date TEXT NOT NULL,
  status TEXT NOT NULL CHECK (status IN ('done','skipped')),
  PRIMARY KEY (habit_id, date)
);

CREATE TABLE workouts_settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL            -- JSON
);

CREATE TABLE workouts_import_log (
  id INTEGER PRIMARY KEY,
  source TEXT NOT NULL CHECK (source IN ('json','neon')),
  mode TEXT NOT NULL CHECK (mode IN ('replace','merge')),
  counts TEXT NOT NULL,          -- JSON object
  warnings TEXT NOT NULL,        -- JSON array
  imported_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
"#,
}];
