//! Migration `agents_016_help_requests`: what agents asked for through the
//! `request_help` tool, the owner's decision and the outcome Dossier sent
//! back to the thread.

pub const HELP_REQUESTS_016: &str = "
CREATE TABLE agents_help_requests (
  id INTEGER PRIMARY KEY,
  thread_id TEXT NOT NULL REFERENCES agents_threads(id) ON DELETE CASCADE,
  run_id INTEGER,
  -- push_branch | preview_deploy | local_preview | open_pr | github_read | question | manual
  action TEXT NOT NULL,
  reason TEXT NOT NULL,
  details TEXT NOT NULL DEFAULT '',
  params_json TEXT NOT NULL DEFAULT '{}',
  -- Identical open requests on a thread are merged on this key.
  dedupe_key TEXT NOT NULL,
  -- pending | approved | running | done | failed | declined | answered
  status TEXT NOT NULL DEFAULT 'pending',
  auto_approved INTEGER NOT NULL DEFAULT 0,
  -- The owner's answer or note.
  note TEXT,
  result TEXT,
  created_at TEXT NOT NULL,
  decided_at TEXT,
  finished_at TEXT,
  -- When the outcome reached the thread (or was returned inline).
  delivered_at TEXT
);
CREATE INDEX agents_help_requests_thread ON agents_help_requests(thread_id, status);
CREATE INDEX agents_help_requests_status ON agents_help_requests(status, created_at);
";
