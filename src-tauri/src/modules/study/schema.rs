//! Study tables. Append-only: add a new migration, never edit one that shipped.

use crate::core::db::Migration;

pub const MIGRATIONS: &[Migration] = &[
    Migration { name: "study_001_schema", sql: SCHEMA_001 },
    Migration { name: "study_002_drop_math", sql: DROP_MATH_002 },
    Migration { name: "study_003_google_calendar_blocks", sql: GCAL_003 },
    Migration { name: "study_004_tutor_sessions", sql: TUTOR_004 },
    Migration {
        // Deleting a tutor session hides it instead, because its counts, misses
        // and notes stay applied; the hidden row still blocks a second paste.
        name: "study_005_tutor_session_hidden",
        sql: "ALTER TABLE study_tutor_sessions ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0;",
    },
    Migration {
        // The score before a reassessment, kept when the new score is entered.
        name: "study_006_assessment_first_score",
        sql: "ALTER TABLE study_assessments ADD COLUMN first_score_text TEXT NOT NULL DEFAULT '';
              ALTER TABLE study_assessments ADD COLUMN first_score_num REAL;",
    },
    // SAT counts are now the sums of study_sat_count_log; study_sat_counts is
    // no longer read or written. Any total the log does not explain becomes a
    // baseline row, so every count stays what it was.
    Migration { name: "study_007_sat_counts_from_log", sql: SAT_COUNTS_FROM_LOG_007 },
    // Course kinds come from the personal config, so the kind and resource
    // group columns lose their fixed CHECK lists; the app validates them.
    Migration { name: "study_008_course_kinds_from_config", sql: COURSE_KINDS_FROM_CONFIG_008 },
];

/// Swaps each constrained column for an unconstrained copy instead of
/// rebuilding the table: dropping `study_courses` would cascade-delete every
/// assessment, because foreign keys stay on inside the migration's transaction.
const COURSE_KINDS_FROM_CONFIG_008: &str = "
ALTER TABLE study_courses ADD COLUMN kind_v2 TEXT;
UPDATE study_courses SET kind_v2 = kind;
ALTER TABLE study_courses DROP COLUMN kind;
ALTER TABLE study_courses RENAME COLUMN kind_v2 TO kind;
ALTER TABLE study_resource_links ADD COLUMN grp_v2 TEXT NOT NULL DEFAULT '';
UPDATE study_resource_links SET grp_v2 = grp;
ALTER TABLE study_resource_links DROP COLUMN grp;
ALTER TABLE study_resource_links RENAME COLUMN grp_v2 TO grp;
";

const SAT_COUNTS_FROM_LOG_007: &str = "
INSERT INTO study_sat_count_log(day, section, delta, kind)
SELECT strftime('%Y-%m-%d', 'now'), s.section,
       s.count - (SELECT COALESCE(SUM(l.delta), 0) FROM study_sat_count_log l WHERE l.section = s.section),
       'baseline'
FROM study_sat_counts s
WHERE s.count <> MAX(0, (SELECT COALESCE(SUM(l.delta), 0) FROM study_sat_count_log l WHERE l.section = s.section));
";

const SCHEMA_001: &str = "
CREATE TABLE study_meta (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

-- One row per calendar day that has been written to. Blocks are normalised so a
-- toggle is one upsert and history survives a renamed schedule.
CREATE TABLE study_days (
  day TEXT PRIMARY KEY,
  broke TEXT NOT NULL DEFAULT '',
  absent INTEGER NOT NULL DEFAULT 0,
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TABLE study_day_blocks (
  day TEXT NOT NULL REFERENCES study_days(day) ON DELETE CASCADE,
  block_key TEXT NOT NULL,
  done INTEGER NOT NULL,
  PRIMARY KEY (day, block_key)
);

-- The school calendar import. Only the latest batch is kept.
CREATE TABLE study_import_batches (
  id INTEGER PRIMARY KEY,
  source TEXT NOT NULL CHECK (source IN ('ics', 'calendar-json', 'dossier')),
  file_name TEXT NOT NULL,
  imported_on TEXT NOT NULL,
  imported_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  timezone TEXT NOT NULL,
  event_count INTEGER NOT NULL,
  first_day TEXT NOT NULL DEFAULT '',
  last_day TEXT NOT NULL DEFAULT ''
);
CREATE TABLE study_imported_events (
  id INTEGER PRIMARY KEY,
  batch_id INTEGER NOT NULL REFERENCES study_import_batches(id) ON DELETE CASCADE,
  day TEXT NOT NULL,
  start_time TEXT NOT NULL DEFAULT '',
  end_time TEXT NOT NULL DEFAULT '',
  title TEXT NOT NULL,
  location TEXT NOT NULL DEFAULT ''
);
CREATE INDEX study_imported_events_day ON study_imported_events(day, start_time);

-- Things written into the calendar by hand. Tests for a tracked course become
-- assessments instead, so one real test is one record.
CREATE TABLE study_calendar_events (
  id INTEGER PRIMARY KEY,
  day TEXT NOT NULL,
  start_time TEXT NOT NULL DEFAULT '',
  end_time TEXT NOT NULL DEFAULT '',
  title TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('test', 'event')),
  class_name TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX study_calendar_events_day ON study_calendar_events(day);

CREATE TABLE study_math_topics (
  slug TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  sub TEXT NOT NULL DEFAULT '',
  attempted INTEGER NOT NULL DEFAULT 0 CHECK (attempted >= 0),
  correct INTEGER NOT NULL DEFAULT 0 CHECK (correct >= 0 AND correct <= attempted),
  ord INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE study_math_exits (
  id INTEGER PRIMARY KEY,
  day TEXT NOT NULL,
  score INTEGER NOT NULL CHECK (score BETWEEN 0 AND 25),
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

CREATE TABLE study_sat_counts (
  section TEXT PRIMARY KEY CHECK (section IN ('math', 'rw')),
  count INTEGER NOT NULL DEFAULT 0 CHECK (count >= 0)
);
-- Every applied bump, dated, so volume can be charted per week and undone
-- more than one level deep. 'baseline' rows carry imported totals.
CREATE TABLE study_sat_count_log (
  id INTEGER PRIMARY KEY,
  day TEXT NOT NULL,
  section TEXT NOT NULL CHECK (section IN ('math', 'rw')),
  delta INTEGER NOT NULL,
  kind TEXT NOT NULL DEFAULT 'bump' CHECK (kind IN ('bump', 'baseline')),
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX study_sat_count_log_day ON study_sat_count_log(day);
CREATE TABLE study_sat_errors (
  id INTEGER PRIMARY KEY,
  day TEXT NOT NULL,
  domain TEXT NOT NULL,
  cause TEXT NOT NULL CHECK (cause IN ('misread', 'concept gap', 'timing', 'careless')),
  note TEXT NOT NULL DEFAULT '',
  resolved INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX study_sat_errors_day ON study_sat_errors(day);
CREATE TABLE study_bluebook_tests (
  id INTEGER PRIMARY KEY,
  day TEXT NOT NULL,
  rw INTEGER CHECK (rw IS NULL OR rw BETWEEN 200 AND 800),
  math INTEGER CHECK (math IS NULL OR math BETWEEN 200 AND 800),
  notes TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

CREATE TABLE study_courses (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  kind TEXT CHECK (kind IS NULL OR kind IN ('precalc', 'physics', 'psych')),
  reassess_deadline TEXT NOT NULL DEFAULT '',
  ord INTEGER NOT NULL DEFAULT 0,
  archived INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
-- Score is kept as typed (\"3\", \"3.5/4\", \"A-\") plus the parsed number.
CREATE TABLE study_assessments (
  id INTEGER PRIMARY KEY,
  course_id INTEGER NOT NULL REFERENCES study_courses(id) ON DELETE CASCADE,
  day TEXT NOT NULL,
  standard TEXT NOT NULL,
  score_text TEXT NOT NULL DEFAULT '',
  score_num REAL,
  reassessed INTEGER NOT NULL DEFAULT 0,
  practiced INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX study_assessments_course ON study_assessments(course_id, day);
CREATE INDEX study_assessments_day ON study_assessments(day);
CREATE TABLE study_albert_sets (
  id INTEGER PRIMARY KEY,
  unit TEXT NOT NULL,
  before_done INTEGER NOT NULL DEFAULT 0,
  after_done INTEGER NOT NULL DEFAULT 0,
  ord INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE study_physics_sheets (
  week TEXT PRIMARY KEY,
  done INTEGER NOT NULL DEFAULT 0,
  miss_topics TEXT NOT NULL DEFAULT ''
);

CREATE TABLE study_milestones (
  slug TEXT PRIMARY KEY,
  label TEXT NOT NULL,
  target TEXT NOT NULL DEFAULT '',
  status INTEGER NOT NULL DEFAULT 0 CHECK (status BETWEEN 0 AND 2),
  ord INTEGER NOT NULL DEFAULT 0,
  status_changed_at TEXT
);
CREATE TABLE study_build_posts (
  week TEXT PRIMARY KEY,
  posted_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TABLE study_flights (
  id INTEGER PRIMARY KEY,
  day TEXT NOT NULL,
  tested TEXT NOT NULL,
  broke TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

-- Applications checklist. Keys are stable (isb, nbtc, repo, essays, rec).
CREATE TABLE study_app_checks (
  key TEXT PRIMARY KEY,
  label TEXT NOT NULL,
  detail TEXT NOT NULL DEFAULT '',
  ord INTEGER NOT NULL DEFAULT 0,
  done INTEGER NOT NULL DEFAULT 0,
  done_at TEXT
);

CREATE TABLE study_reviews (
  week TEXT PRIMARY KEY,
  worked TEXT NOT NULL DEFAULT '',
  didnt TEXT NOT NULL DEFAULT '',
  number_moved TEXT NOT NULL DEFAULT '',
  priority TEXT NOT NULL DEFAULT '',
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

-- Plan content that used to be code constants, now editable in the app.
-- list: 'sat' (SAT calendar), 'apps' (applications timeline), 'build' (build windows).
CREATE TABLE study_timeline_items (
  id INTEGER PRIMARY KEY,
  list TEXT NOT NULL CHECK (list IN ('sat', 'apps', 'build')),
  when_label TEXT NOT NULL,
  what TEXT NOT NULL,
  day TEXT NOT NULL DEFAULT '',
  ord INTEGER NOT NULL DEFAULT 0
);
-- grp: a course kind or 'sat'. section: channel | primary | unit | extra | link.
CREATE TABLE study_resource_links (
  id INTEGER PRIMARY KEY,
  grp TEXT NOT NULL CHECK (grp IN ('precalc', 'physics', 'psych', 'sat')),
  section TEXT NOT NULL CHECK (section IN ('channel', 'primary', 'unit', 'extra', 'link')),
  label TEXT NOT NULL,
  url TEXT NOT NULL,
  note TEXT NOT NULL DEFAULT '',
  ord INTEGER NOT NULL DEFAULT 0
);

-- Reminders already delivered, so each one fires once.
CREATE TABLE study_reminders_sent (
  key TEXT PRIMARY KEY,
  sent_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
";

/// The geometry-topic tracker was removed from the plan; its two tables go with it.
const DROP_MATH_002: &str = "
DROP TABLE IF EXISTS study_math_exits;
DROP TABLE IF EXISTS study_math_topics;
";

/// Study blocks written to Google Calendar (opt-in, `study.google_blocks`).
/// `study_gcal_calendars`: the "Dossier · Study" calendar Dossier created on
/// each account, so it is created once and reused. `study_gcal_events`: which
/// Google event holds which block (`dossier_id` = `study:<day>:<block key>`,
/// also stored in the event's private extended properties).
const GCAL_003: &str = "
CREATE TABLE study_gcal_calendars (
  account TEXT PRIMARY KEY,
  calendar_id TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TABLE study_gcal_events (
  dossier_id TEXT NOT NULL,
  account TEXT NOT NULL,
  calendar_id TEXT NOT NULL,
  event_id TEXT NOT NULL,
  day TEXT NOT NULL,
  fingerprint TEXT NOT NULL,
  synced_at TEXT NOT NULL,
  PRIMARY KEY (account, dossier_id)
);
CREATE INDEX study_gcal_events_day ON study_gcal_events(day);
";

/// Tutor sessions logged from the summary block a Claude tutor session ends
/// with: the pasted text and what it was parsed into. Deleting a row removes
/// only this history entry, never what the session wrote elsewhere.
const TUTOR_004: &str = "
CREATE TABLE study_tutor_sessions (
  id INTEGER PRIMARY KEY,
  day TEXT NOT NULL,
  subject TEXT NOT NULL DEFAULT '',
  raw TEXT NOT NULL,
  parsed_json TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX study_tutor_sessions_day ON study_tutor_sessions(day, created_at);
";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::Db;

    #[test]
    fn course_kinds_open_up_and_assessments_survive() {
        let db = Db::open_in_memory().unwrap();
        let at = MIGRATIONS.iter().position(|m| m.name == "study_008_course_kinds_from_config").unwrap();
        let (before, after) = MIGRATIONS.split_at(at);
        db.migrate(&[before]).unwrap();
        db.with(|c| {
            c.execute_batch(
                "INSERT INTO study_courses(id, name, kind, ord) VALUES (1, 'Physics', 'physics', 2), (2, 'Art', NULL, 3);
                 INSERT INTO study_assessments(course_id, day, standard, score_text) VALUES (1, '2026-10-06', 'Unit 1', '3');
                 INSERT INTO study_resource_links(grp, section, label, url) VALUES ('physics', 'unit', 'Kinematics', 'https://a.b');",
            )?;
            assert!(c.execute("INSERT INTO study_courses(name, kind) VALUES ('History', 'history')", []).is_err());
            Ok(())
        })
        .unwrap();
        db.migrate(&[after]).unwrap();
        db.with(|c| {
            let kept: (String, String, i64) = c.query_row(
                "SELECT c.kind, a.score_text, c.ord FROM study_assessments a JOIN study_courses c ON c.id = a.course_id",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            assert_eq!(kept, ("physics".into(), "3".into(), 2));
            let blank: Option<String> = c.query_row("SELECT kind FROM study_courses WHERE id = 2", [], |r| r.get(0))?;
            assert_eq!(blank, None);
            c.execute("INSERT INTO study_courses(name, kind) VALUES ('History', 'history')", [])?;
            c.execute("INSERT INTO study_resource_links(grp, section, label, url) VALUES ('history', 'unit', 'Rome', 'https://a.b')", [])?;
            let grp: String = c.query_row("SELECT grp FROM study_resource_links WHERE label = 'Kinematics'", [], |r| r.get(0))?;
            assert_eq!(grp, "physics");
            let bad = c.execute("INSERT INTO study_resource_links(grp, section, label, url) VALUES ('history', 'video', 'x', 'y')", []);
            assert!(bad.is_err(), "sections are still checked");
            c.execute("DELETE FROM study_courses WHERE id = 1", [])?;
            let left: i64 = c.query_row("SELECT COUNT(*) FROM study_assessments", [], |r| r.get(0))?;
            assert_eq!(left, 0, "the cascade still points at the courses table");
            Ok(())
        })
        .unwrap();
    }
}
