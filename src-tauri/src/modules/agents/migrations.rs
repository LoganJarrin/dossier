//! Append-only migrations for the agents module. Never edit a shipped entry;
//! add `agents_NNN_*` after it.

use crate::core::db::Migration;

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        name: "agents_001_repos",
        sql: "CREATE TABLE agents_repos (
                id INTEGER PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                path TEXT NOT NULL,
                remote TEXT,
                default_branch TEXT NOT NULL DEFAULT 'main',
                rules TEXT NOT NULL DEFAULT '',
                setup_script TEXT NOT NULL DEFAULT '',
                enabled INTEGER NOT NULL DEFAULT 1,
                remote_control INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
              );",
    },
    Migration {
        name: "agents_002_threads",
        sql: "CREATE TABLE agents_threads (
                id TEXT PRIMARY KEY,
                repo_id INTEGER NOT NULL REFERENCES agents_repos(id) ON DELETE CASCADE,
                title TEXT NOT NULL,
                branch TEXT NOT NULL,
                worktree_path TEXT NOT NULL,
                base_ref TEXT NOT NULL,
                session_id TEXT NOT NULL,
                model TEXT NOT NULL,
                permission_mode TEXT NOT NULL,
                state TEXT NOT NULL DEFAULT 'idle',
                created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
                updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
                archived INTEGER NOT NULL DEFAULT 0
              );
              CREATE INDEX agents_threads_repo ON agents_threads(repo_id, archived);",
    },
    Migration {
        name: "agents_003_runs",
        sql: "CREATE TABLE agents_runs (
                id INTEGER PRIMARY KEY,
                thread_id TEXT NOT NULL REFERENCES agents_threads(id) ON DELETE CASCADE,
                prompt TEXT NOT NULL,
                state TEXT NOT NULL DEFAULT 'queued',
                started_at TEXT,
                ended_at TEXT,
                cost_usd REAL,
                num_turns INTEGER,
                input_tokens INTEGER,
                output_tokens INTEGER,
                result_text TEXT,
                error TEXT,
                exit_code INTEGER,
                reviewed INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
              );
              CREATE INDEX agents_runs_thread ON agents_runs(thread_id, id);
              CREATE INDEX agents_runs_state ON agents_runs(state, reviewed);",
    },
    Migration {
        name: "agents_004_events",
        sql: "CREATE TABLE agents_events (
                id INTEGER PRIMARY KEY,
                run_id INTEGER NOT NULL REFERENCES agents_runs(id) ON DELETE CASCADE,
                seq INTEGER NOT NULL,
                kind TEXT NOT NULL,
                subtype TEXT,
                json TEXT NOT NULL,
                at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
              );
              CREATE UNIQUE INDEX agents_events_run_seq ON agents_events(run_id, seq);",
    },
    Migration {
        name: "agents_005_permissions",
        sql: "CREATE TABLE agents_permission_requests (
                id INTEGER PRIMARY KEY,
                run_id INTEGER NOT NULL REFERENCES agents_runs(id) ON DELETE CASCADE,
                request_id TEXT NOT NULL,
                tool_name TEXT NOT NULL,
                input_json TEXT NOT NULL,
                state TEXT NOT NULL DEFAULT 'pending',
                decided_at TEXT,
                message TEXT,
                created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
              );
              CREATE INDEX agents_permissions_run ON agents_permission_requests(run_id, state);",
    },
    Migration {
        name: "agents_006_summaries",
        sql: "CREATE TABLE agents_summaries (
                run_id INTEGER PRIMARY KEY REFERENCES agents_runs(id) ON DELETE CASCADE,
                files_changed INTEGER NOT NULL DEFAULT 0,
                insertions INTEGER NOT NULL DEFAULT 0,
                deletions INTEGER NOT NULL DEFAULT 0,
                numstat_json TEXT NOT NULL DEFAULT '[]',
                commits_json TEXT NOT NULL DEFAULT '[]',
                uncommitted_json TEXT NOT NULL DEFAULT '[]',
                diff_stat TEXT NOT NULL DEFAULT ''
              );",
    },
    Migration {
        name: "agents_007_remote_sessions",
        sql: "CREATE TABLE agents_remote_sessions (
                id INTEGER PRIMARY KEY,
                source TEXT NOT NULL,
                session_id TEXT NOT NULL,
                repo_id INTEGER REFERENCES agents_repos(id) ON DELETE SET NULL,
                cwd TEXT,
                branch TEXT,
                title TEXT,
                state TEXT NOT NULL DEFAULT 'active',
                last_message TEXT,
                url TEXT,
                updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
              );
              CREATE UNIQUE INDEX agents_remote_sessions_key ON agents_remote_sessions(source, session_id);",
    },
    Migration {
        name: "agents_008_usage_guard",
        sql: "ALTER TABLE agents_runs ADD COLUMN model TEXT;
              ALTER TABLE agents_runs ADD COLUMN model_reason TEXT;
              ALTER TABLE agents_runs ADD COLUMN resume_at INTEGER;
              ALTER TABLE agents_runs ADD COLUMN pauses INTEGER NOT NULL DEFAULT 0;
              ALTER TABLE agents_runs ADD COLUMN usage_override INTEGER NOT NULL DEFAULT 0;
              CREATE INDEX agents_runs_resume ON agents_runs(state, resume_at);
              CREATE TABLE agents_usage (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                status TEXT NOT NULL,
                limit_type TEXT,
                utilization REAL,
                resets_at INTEGER,
                overage_status TEXT,
                source TEXT NOT NULL,
                observed_at TEXT NOT NULL
              );
              UPDATE agents_threads SET model = 'opus' WHERE model NOT IN ('auto', 'opus', 'fable');",
    },
    Migration {
        name: "agents_009_merge",
        sql: "CREATE TABLE agents_thread_merge (
                thread_id TEXT PRIMARY KEY REFERENCES agents_threads(id) ON DELETE CASCADE,
                pr_number INTEGER,
                pr_url TEXT,
                pr_state TEXT NOT NULL DEFAULT 'none',
                ci_state TEXT NOT NULL DEFAULT 'none',
                checks_json TEXT NOT NULL DEFAULT '[]',
                ci_checked_at TEXT,
                merged_at TEXT,
                updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
              );
              CREATE TABLE agents_repo_settings (
                repo_id INTEGER PRIMARY KEY REFERENCES agents_repos(id) ON DELETE CASCADE,
                merge_method TEXT NOT NULL DEFAULT 'squash',
                handoff_enabled INTEGER NOT NULL DEFAULT 0,
                handoff_path TEXT NOT NULL DEFAULT ''
              );",
    },
    Migration {
        name: "agents_010_handoffs",
        sql: "CREATE TABLE agents_handoffs (
                id INTEGER PRIMARY KEY,
                run_id INTEGER NOT NULL UNIQUE,
                thread_id TEXT NOT NULL,
                repo_id INTEGER NOT NULL REFERENCES agents_repos(id) ON DELETE CASCADE,
                day TEXT NOT NULL,
                thread_title TEXT NOT NULL,
                model TEXT NOT NULL,
                state TEXT NOT NULL,
                prompt TEXT NOT NULL,
                summary TEXT NOT NULL DEFAULT '',
                files_json TEXT NOT NULL DEFAULT '[]',
                commits_json TEXT NOT NULL DEFAULT '[]',
                insertions INTEGER NOT NULL DEFAULT 0,
                deletions INTEGER NOT NULL DEFAULT 0,
                pr_number INTEGER,
                pr_url TEXT,
                ended_at TEXT NOT NULL
              );
              CREATE INDEX agents_handoffs_repo ON agents_handoffs(repo_id, ended_at);
              CREATE INDEX agents_handoffs_thread ON agents_handoffs(thread_id);",
    },
    Migration { name: "agents_011_mail_automations", sql: super::mail_auto::schema::MAIL_AUTOMATIONS_011 },
    Migration { name: "agents_012_hide_internal_sessions", sql: super::mail_auto::schema::HIDE_INTERNAL_SESSIONS_012 },
    Migration { name: "agents_013_dependabot", sql: super::dependabot::schema::DEPENDABOT_013 },
    Migration { name: "agents_014_ci_watch", sql: super::ci_watch::schema::CI_WATCH_014 },
    Migration {
        // Per-run usage from the CLI's `result` event; older runs keep NULLs.
        name: "agents_015_usage",
        sql: "ALTER TABLE agents_runs ADD COLUMN duration_ms INTEGER;
              ALTER TABLE agents_runs ADD COLUMN cache_read_tokens INTEGER;
              ALTER TABLE agents_runs ADD COLUMN cache_creation_tokens INTEGER;
              CREATE INDEX IF NOT EXISTS agents_runs_ended ON agents_runs(ended_at);",
    },
    Migration { name: "agents_016_help_requests", sql: super::help::schema::HELP_REQUESTS_016 },
    Migration {
        // `prompt_delivered`: bytes of `prompt` the agent has been given, so
        // text appended while a resumed run waits is sent after the nudge
        // (NULL on older runs counts as all of it). `pause_reason` says why a
        // run is `paused_limit`: 'usage' or 'restart' (restarts always resume).
        name: "agents_017_run_lifecycle",
        sql: "ALTER TABLE agents_runs ADD COLUMN prompt_delivered INTEGER;
              ALTER TABLE agents_runs ADD COLUMN pause_reason TEXT CHECK (pause_reason IN ('usage', 'restart'));
              UPDATE agents_runs SET pause_reason = CASE WHEN error LIKE 'interrupted when Dossier restarted%' THEN 'restart' ELSE 'usage' END
               WHERE state = 'paused_limit';",
    },
    Migration { name: "agents_018_standing_threads", sql: super::inbox::STANDING_THREADS_018 },
    Migration {
        // The session rules "Allow for this session" sends back, already cut
        // down by `policy::session_updates`; NULL when the prompt offers none.
        name: "agents_019_permission_suggestions",
        sql: "ALTER TABLE agents_permission_requests ADD COLUMN suggestions_json TEXT;",
    },
    Migration { name: "agents_020_items", sql: super::items_store::ITEMS_020 },
    Migration {
        // Where a thread's title came from, so an AI title never replaces one
        // the owner chose. Standing threads were given their titles on purpose.
        name: "agents_021_thread_title_source",
        sql: "ALTER TABLE agents_threads ADD COLUMN title_source TEXT NOT NULL DEFAULT 'prompt' CHECK (title_source IN ('prompt', 'ai', 'user'));
              UPDATE agents_threads SET title_source = 'user' WHERE id IN (SELECT thread_id FROM agents_standing_threads);",
    },
    Migration {
        // When the owner pinned the thread; NULL when it isn't pinned.
        name: "agents_022_thread_pins",
        sql: "ALTER TABLE agents_threads ADD COLUMN pinned_at TEXT;",
    },
    Migration {
        // `effort`: the thread's `--effort` (NULL leaves the CLI default).
        // `/clear` sets `new_session_next`; the next run queued takes it as
        // `agents_runs.new_session` and starts a fresh Claude session.
        name: "agents_023_effort_and_sessions",
        sql: "ALTER TABLE agents_threads ADD COLUMN effort TEXT CHECK (effort IN ('low', 'medium', 'high', 'max'));
              ALTER TABLE agents_threads ADD COLUMN new_session_next INTEGER NOT NULL DEFAULT 0;
              ALTER TABLE agents_runs ADD COLUMN new_session INTEGER NOT NULL DEFAULT 0;",
    },
    Migration {
        // Follow-ups the owner queued while a run was live, delivered as the
        // next run when it ends; `images_json` lists worktree-relative image
        // attachments (also on runs) sent to Claude as image blocks.
        name: "agents_024_queued_messages",
        sql: "CREATE TABLE agents_queued_messages (
                id INTEGER PRIMARY KEY,
                thread_id TEXT NOT NULL REFERENCES agents_threads(id) ON DELETE CASCADE,
                text TEXT NOT NULL,
                images_json TEXT NOT NULL DEFAULT '[]',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
              );
              CREATE INDEX agents_queued_messages_thread ON agents_queued_messages(thread_id, id);
              ALTER TABLE agents_runs ADD COLUMN images_json TEXT NOT NULL DEFAULT '[]';",
    },
    Migration { name: "agents_025_item_parent", sql: super::items_store::ITEM_PARENT_025 },
    Migration {
        // Commits snapshotting the worktree when a run started and ended
        // (`refs/dossier/runs/<id>/start|end`, see checkpoints.rs); NULL on
        // older runs, when the snapshot failed, or once the refs were deleted.
        name: "agents_026_run_checkpoints",
        sql: "ALTER TABLE agents_runs ADD COLUMN start_sha TEXT;
              ALTER TABLE agents_runs ADD COLUMN end_sha TEXT;",
    },
    Migration {
        // Forks and side chats. `forked_from_*`: the thread and run a fork
        // was made from. `side_of_thread_id`: a side chat's thread (side
        // chats stay out of the thread lists). `fork_session_id`: the Claude
        // session the thread's first launch forks (`--resume <it>
        // --fork-session`); cleared once the CLI reports the new session.
        name: "agents_027_forks",
        sql: "ALTER TABLE agents_threads ADD COLUMN forked_from_thread_id TEXT;
              ALTER TABLE agents_threads ADD COLUMN forked_from_run_id INTEGER;
              ALTER TABLE agents_threads ADD COLUMN side_of_thread_id TEXT;
              ALTER TABLE agents_threads ADD COLUMN fork_session_id TEXT;
              CREATE INDEX agents_threads_side_of ON agents_threads(side_of_thread_id) WHERE side_of_thread_id IS NOT NULL;",
    },
    Migration {
        // "Rewind to before this run" (rewind.rs). Each rewind is a row:
        // `run_id` the run it went back before, `last_run_id` the thread's
        // newest run then (undo is offered until a newer run exists),
        // `target_sha` the start checkpoint the files went back to and
        // `undo_sha` the worktree snapshot taken first, kept alive by
        // `undo_ref` (both NULL for a conversation-only rewind),
        // `prev_new_session` the thread's `/clear` flag before, for undo.
        // Rewound runs keep their items; `rewound_at` dims them.
        name: "agents_028_rewind",
        sql: "CREATE TABLE agents_rewinds (
                id INTEGER PRIMARY KEY,
                thread_id TEXT NOT NULL REFERENCES agents_threads(id) ON DELETE CASCADE,
                run_id INTEGER NOT NULL,
                last_run_id INTEGER NOT NULL,
                files INTEGER NOT NULL,
                target_sha TEXT,
                undo_sha TEXT,
                undo_ref TEXT,
                prev_new_session INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                undone_at TEXT
              );
              CREATE INDEX agents_rewinds_thread ON agents_rewinds(thread_id, id);
              ALTER TABLE agents_runs ADD COLUMN rewound_at TEXT;
              ALTER TABLE agents_runs ADD COLUMN rewind_id INTEGER;",
    },
    Migration {
        // The GitHub loop (github_store.rs). `agents_thread_github`: per
        // thread, the issue it was started from (the PR body gets "Closes
        // #n"), the existing PR branch a "Work on PR" thread pushes to
        // instead of a `dossier/…` one, and "Merge when checks pass" with the
        // reason it last turned itself off. `agents_pr_watch`: per thread and
        // PR, the newest review, conversation comment and inline comment ids
        // already seen, the ids of pending (unsubmitted) reviews and their
        // inline comments at the last read (delivered once submitted, though
        // their ids are below the cursor by then), and whether a conflict was
        // already reported, so each is delivered to the thread once.
        // `pr_watch`: the per-repo switch.
        name: "agents_029_github_loop",
        sql: "CREATE TABLE agents_thread_github (
                thread_id TEXT PRIMARY KEY REFERENCES agents_threads(id) ON DELETE CASCADE,
                issue_number INTEGER,
                pr_branch TEXT,
                auto_merge INTEGER NOT NULL DEFAULT 0,
                auto_merge_note TEXT,
                updated_at TEXT NOT NULL
              );
              CREATE TABLE agents_pr_watch (
                thread_id TEXT NOT NULL REFERENCES agents_threads(id) ON DELETE CASCADE,
                pr_number INTEGER NOT NULL,
                review_id INTEGER NOT NULL DEFAULT 0,
                comment_id INTEGER NOT NULL DEFAULT 0,
                inline_id INTEGER NOT NULL DEFAULT 0,
                conflict INTEGER NOT NULL DEFAULT 0,
                pending_reviews TEXT NOT NULL DEFAULT '',
                pending_inline TEXT NOT NULL DEFAULT '',
                updated_at TEXT NOT NULL,
                PRIMARY KEY (thread_id, pr_number)
              );
              ALTER TABLE agents_repo_settings ADD COLUMN pr_watch INTEGER NOT NULL DEFAULT 1;",
    },
    Migration {
        // Settle and snooze (settle.rs). `settled_at`: done for now, listed
        // under Settled until a new run reopens it; `settle_reason` is 'owner',
        // 'idle' or 'merged'. `snoozed_until`: hidden (and its notifications
        // muted) until then; once it passes the wake job clears it and sets
        // `woke_at`, the marker shown until the owner opens the thread.
        // `agents_repo_lifecycle`: per-repo settle script (run in the worktree
        // when a thread settles) and the auto-pull switch (repo_lifecycle.rs).
        name: "agents_030_settle_snooze",
        sql: "ALTER TABLE agents_threads ADD COLUMN settled_at TEXT;
              ALTER TABLE agents_threads ADD COLUMN settle_reason TEXT;
              ALTER TABLE agents_threads ADD COLUMN snoozed_until TEXT;
              ALTER TABLE agents_threads ADD COLUMN woke_at TEXT;
              CREATE INDEX agents_threads_snoozed ON agents_threads(snoozed_until) WHERE snoozed_until IS NOT NULL;
              CREATE TABLE agents_repo_lifecycle (
                repo_id INTEGER PRIMARY KEY REFERENCES agents_repos(id) ON DELETE CASCADE,
                settle_script TEXT NOT NULL DEFAULT '',
                settle_timeout_secs INTEGER NOT NULL DEFAULT 300,
                auto_pull INTEGER NOT NULL DEFAULT 0
              );",
    },
    Migration {
        // Scheduled prompts (schedules/): one row per schedule; a continuing
        // schedule's thread is kept in `agents_standing_threads` as kind
        // 'schedule' with the schedule as owner.
        name: "agents_031_scheduled_prompts",
        sql: super::schedules::store::SCHEDULES_031,
    },
];
