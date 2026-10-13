//! Migrations `agents_011_mail_automations` (rules, the thread each rule keeps
//! per repository, and every email a rule has handled) and
//! `agents_012_hide_internal_sessions` (Dossier's own headless `claude -p`
//! calls that hooks recorded as remote sessions).

pub const MAIL_AUTOMATIONS_011: &str = "
CREATE TABLE agents_mail_rules (
  id INTEGER PRIMARY KEY,
  enabled INTEGER NOT NULL DEFAULT 0,
  name TEXT NOT NULL,
  -- Gmail account the rule watches; NULL = every connected account.
  account TEXT,
  -- JSON array of lowercased addresses or domains.
  senders_json TEXT NOT NULL DEFAULT '[]',
  subject_regex TEXT,
  kind TEXT NOT NULL DEFAULT 'generic',
  repo_id INTEGER REFERENCES agents_repos(id) ON DELETE SET NULL,
  -- JSON object: Vercel project name -> repo id.
  project_repos_json TEXT NOT NULL DEFAULT '{}',
  thread_title TEXT NOT NULL,
  model TEXT NOT NULL DEFAULT 'auto',
  last_triggered TEXT,
  last_error TEXT,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
-- One long-lived thread per rule and repository; replaced when archived.
CREATE TABLE agents_mail_rule_threads (
  rule_id INTEGER NOT NULL REFERENCES agents_mail_rules(id) ON DELETE CASCADE,
  repo_id INTEGER NOT NULL REFERENCES agents_repos(id) ON DELETE CASCADE,
  thread_id TEXT NOT NULL,
  PRIMARY KEY (rule_id, repo_id)
);
-- Every email a rule handled: sent (in a message to the thread), duplicate
-- (same issue or deployment within 12 h) or unmapped (no repository).
CREATE TABLE agents_mail_triggers (
  rule_id INTEGER NOT NULL REFERENCES agents_mail_rules(id) ON DELETE CASCADE,
  account TEXT NOT NULL,
  message_id TEXT NOT NULL,
  dedupe_key TEXT NOT NULL,
  status TEXT NOT NULL,
  thread_id TEXT,
  subject TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  PRIMARY KEY (rule_id, account, message_id)
);
CREATE INDEX agents_mail_triggers_key ON agents_mail_triggers(rule_id, dedupe_key, created_at);
CREATE INDEX agents_mail_triggers_message ON agents_mail_triggers(account, message_id);
";

/// Dossier's briefing calls ran `claude -p` from `/` with no repository.
pub const HIDE_INTERNAL_SESSIONS_012: &str = "
DELETE FROM agents_remote_sessions
 WHERE source = 'hook' AND repo_id IS NULL AND (cwd = '/' OR cwd LIKE '%/dossier-llm');
";
