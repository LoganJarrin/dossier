//! Migration `agents_013_dependabot`: one row per Dependabot check (its
//! outcome and JSON report; the newest `ok` row is the last successful run
//! that makes the check weekly across restarts), and the long-lived thread
//! each registered repository's findings go to.

pub const DEPENDABOT_013: &str = "
CREATE TABLE agents_dependabot_runs (
  id INTEGER PRIMARY KEY,
  started_at TEXT NOT NULL,
  finished_at TEXT NOT NULL,
  -- ok | failed | network (the network dropped; retried when it is back)
  status TEXT NOT NULL,
  -- schedule | manual
  trigger TEXT NOT NULL,
  error TEXT,
  prs INTEGER NOT NULL DEFAULT 0,
  alerts INTEGER NOT NULL DEFAULT 0,
  summary_json TEXT NOT NULL DEFAULT '{}'
);
CREATE INDEX agents_dependabot_runs_status ON agents_dependabot_runs(status, finished_at);
CREATE TABLE agents_dependabot_threads (
  repo_id INTEGER PRIMARY KEY REFERENCES agents_repos(id) ON DELETE CASCADE,
  thread_id TEXT NOT NULL,
  -- PR and alert numbers last sent, so a manual check does not resend them.
  last_fingerprint TEXT,
  last_sent_at TEXT
);
";
