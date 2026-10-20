//! Migration `agents_014_ci_watch`: one row per CI failures check, the CI
//! thread and first-check baseline per registered repository, and every
//! workflow run already handled (sent, covered by a newer run in the same
//! message, or marked seen on the first check), pruned after a week.

pub const CI_WATCH_014: &str = "
CREATE TABLE agents_ci_checks (
  id INTEGER PRIMARY KEY,
  started_at TEXT NOT NULL,
  finished_at TEXT NOT NULL,
  -- ok | failed | network (the network dropped; retried when it is back)
  status TEXT NOT NULL,
  -- schedule | manual
  trigger TEXT NOT NULL,
  error TEXT,
  sent INTEGER NOT NULL DEFAULT 0,
  summary_json TEXT NOT NULL DEFAULT '{}'
);
CREATE TABLE agents_ci_repos (
  repo_id INTEGER PRIMARY KEY REFERENCES agents_repos(id) ON DELETE CASCADE,
  thread_id TEXT,
  -- Set on the repository's first check, when existing failures are marked seen.
  baseline_at TEXT
);
CREATE TABLE agents_ci_seen (
  repo_id INTEGER NOT NULL REFERENCES agents_repos(id) ON DELETE CASCADE,
  run_id INTEGER NOT NULL,
  -- sent | covered | baseline
  outcome TEXT NOT NULL,
  workflow TEXT NOT NULL DEFAULT '',
  branch TEXT NOT NULL DEFAULT '',
  title TEXT NOT NULL DEFAULT '',
  url TEXT NOT NULL DEFAULT '',
  thread_id TEXT,
  handled_at TEXT NOT NULL,
  PRIMARY KEY (repo_id, run_id)
);
CREATE INDEX agents_ci_seen_recent ON agents_ci_seen(outcome, handled_at);
";
