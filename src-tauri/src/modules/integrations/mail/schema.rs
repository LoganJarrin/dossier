//! Migration `integrations_006_mail_folders`: a folder per stored message,
//! the header facts the classifier needs to re-file mail when rules change,
//! owner-made folders and rules, and messages dismissed inside Dossier.

pub const MAIL_FOLDERS_006: &str = "
ALTER TABLE integrations_mail ADD COLUMN list_id TEXT;
ALTER TABLE integrations_mail ADD COLUMN to_me INTEGER NOT NULL DEFAULT 0;
ALTER TABLE integrations_mail ADD COLUMN bulk INTEGER NOT NULL DEFAULT 0;
-- Built-in id (important, github, dev, school, receipts, newsletters, social,
-- promotions, other) or a custom folder id ('c_' + slug).
ALTER TABLE integrations_mail ADD COLUMN folder TEXT NOT NULL DEFAULT 'other';
-- Sub-group inside the folder, e.g. 'owner/repo' for GitHub.
ALTER TABLE integrations_mail ADD COLUMN folder_group TEXT;
CREATE INDEX integrations_mail_folder ON integrations_mail(folder);
CREATE TABLE integrations_mail_folders (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL UNIQUE COLLATE NOCASE,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
-- pattern: a lowercased full address (jane@x.com) or a domain (x.com, which
-- also covers its subdomains). Rules beat the built-in classifier.
CREATE TABLE integrations_mail_rules (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  pattern TEXT NOT NULL UNIQUE,
  folder TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
-- Hidden in Dossier only; Gmail is never written to (gmail.readonly).
CREATE TABLE integrations_mail_dismissed (
  account TEXT NOT NULL,
  message_id TEXT NOT NULL,
  dismissed_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  PRIMARY KEY (account, message_id)
);
";
