//! Append-only SQL for the notes migrations. Never edit a shipped migration.

pub const PAGES_001: &str = "
CREATE TABLE notes_pages (
    id           TEXT PRIMARY KEY,                 -- uuid v4
    parent_id    TEXT REFERENCES notes_pages(id) ON DELETE CASCADE,
    title        TEXT NOT NULL DEFAULT '',
    icon         TEXT,                             -- emoji
    content_json TEXT NOT NULL DEFAULT '[]',       -- BlockNote document
    plain_text   TEXT NOT NULL DEFAULT '',         -- projection for search
    position     REAL NOT NULL DEFAULT 0,
    favorite     INTEGER NOT NULL DEFAULT 0,
    linked_kind  TEXT,                             -- e.g. agents.thread, notes.daily
    linked_id    TEXT,
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL,
    deleted_at   TEXT                              -- set while in trash
);
CREATE INDEX notes_pages_parent ON notes_pages(parent_id, position);
CREATE INDEX notes_pages_updated ON notes_pages(updated_at);
CREATE UNIQUE INDEX notes_pages_link ON notes_pages(linked_kind, linked_id)
    WHERE linked_kind IS NOT NULL;

-- Standalone FTS table kept in sync by triggers. page_id is UNINDEXED so the
-- index never depends on notes_pages' implicit rowid (which VACUUM may change).
CREATE VIRTUAL TABLE notes_pages_fts USING fts5(
    page_id UNINDEXED,
    title,
    plain_text,
    tokenize = 'unicode61 remove_diacritics 2'
);
CREATE TRIGGER notes_pages_fts_ai AFTER INSERT ON notes_pages BEGIN
    INSERT INTO notes_pages_fts(page_id, title, plain_text)
    VALUES (new.id, new.title, new.plain_text);
END;
CREATE TRIGGER notes_pages_fts_au AFTER UPDATE OF title, plain_text ON notes_pages
WHEN old.title IS NOT new.title OR old.plain_text IS NOT new.plain_text BEGIN
    DELETE FROM notes_pages_fts WHERE page_id = old.id;
    INSERT INTO notes_pages_fts(page_id, title, plain_text)
    VALUES (new.id, new.title, new.plain_text);
END;
CREATE TRIGGER notes_pages_fts_ad AFTER DELETE ON notes_pages BEGIN
    DELETE FROM notes_pages_fts WHERE page_id = old.id;
END;
";

pub const COMMENTS_002: &str = "
CREATE TABLE notes_comments (
    id          TEXT PRIMARY KEY,                  -- uuid v4
    target_kind TEXT NOT NULL,                     -- e.g. agents.run
    target_id   TEXT NOT NULL,
    anchor_json TEXT,                              -- { file?, line?, quote? }
    body        TEXT NOT NULL,                     -- markdown
    resolved    INTEGER NOT NULL DEFAULT 0,
    parent_id   TEXT REFERENCES notes_comments(id) ON DELETE CASCADE,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);
CREATE INDEX notes_comments_target ON notes_comments(target_kind, target_id);
CREATE INDEX notes_comments_open ON notes_comments(resolved, created_at)
    WHERE parent_id IS NULL;
";

/// Trash batches: every page trashed in one action shares a batch id, so a
/// restore brings back exactly that action. Pages already in the trash keep
/// their old grouping by trash time.
pub const TRASH_BATCH_003: &str = "
ALTER TABLE notes_pages ADD COLUMN trash_batch TEXT;
UPDATE notes_pages SET trash_batch = deleted_at WHERE deleted_at IS NOT NULL;
";
