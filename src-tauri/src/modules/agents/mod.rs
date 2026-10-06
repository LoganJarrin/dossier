//! agents module. Owns its tables (migrations named `agents_NNN_*`) and commands
//! (named `agents_*`). See docs/ARCHITECTURE.md.
//!
//! Layout: `repos` (registry + seed), `worktrees`, `threads`/`runs` (commands),
//! `supervisor` (queue actor) → `driver` (one claude process per run) using
//! `stream` (NDJSON parsing), `policy` (permission decisions) and `store` (DB);
//! `event_cap` (size caps for stored stream lines) with `transcript_upgrade`
//! (the one-time rewrite of transcripts stored before it); `items` (pure fold
//! of stream lines into typed transcript items) and `items_store` (their table,
//! paging and the `agents://item-changed` event); `retention` (raw lines of runs
//! finished over 30 days ago are pruned daily; items stay);
//! `lifecycle` is the only writer of run/thread state, pauses, archiving,
//! settle/snooze and permission prompts, and the only emitter of
//! `agents://thread-updated`; `settle` (settle and snooze commands, the
//! auto-settle rules, the wake job, muting a snoozed thread's notifications)
//! with `repo_lifecycle` (per-repo settle script and auto-pull switch);
//! `queries` answers read-only run/thread questions for agents and other modules;
//! `inbox` hands automation messages to agent threads (one delivery rule) and
//! `compose` holds the fences, caps and plurals every agent-bound message uses;
//! `composer` backs the thread composer (attachments written into the
//! worktree, follow-ups held for the next run, `/clear`, the `/` menu);
//! `fork` ("Fork from here": a new thread and worktree from a run's end
//! state, its first run `--resume <source> --fork-session`) and `side`
//! (`/side` chats: hidden read-only threads forked from a thread's session);
//! `path_guard`/`path_guard_bash`/`path_guard_shell` (what a run may touch:
//! its worktree, plus read-only access to the original checkout), enforced
//! by `path_hook`/`path_hook_check` (a fail-closed PreToolUse hook for every
//! run) with `driver_guard`/`driver_cli` on the driver side; `sandbox`
//! (Claude Code's OS sandbox for every run, fail closed) and `agent_env` /
//! `agent_cache` (tool caches kept in Dossier's agent cache folder);
//! `routing` (Auto model choice), `usage`/`usage_store`/`guard` (usage guard:
//! limit state, hold, pause and auto-resume); `usage_report`/`usage_report_store`
//! (agent time, tokens and estimated cost per repository over a window);
//! `branches` (the composer's base-branch picker) and `auto_pull` (fetch
//! and fast-forward the default branch before a new worktree, per repo);
//! `diff`/`diff_sources` (the diff pane: run, uncommitted, branch, commit),
//! `checkpoints` (worktree snapshot refs at each run's start and end),
//! `rewind`/`rewind_note` ("Rewind to before this run": files back to the
//! run's start checkpoint, a fresh session told about the earlier runs, undo),
//! `cleanup` (the daily worktree auto-cleanup and its report),
//! `activity` (git stats, gh PRs, cloud-branch poller), `hooks_http`
//! (loopback hook receiver), `hooks_install`, `remote` (remote-control);
//! `pr`/`ci`/`merge_store`/`pr_format` (PR → CI → merge loop, gh calls via `gh`)
//! with `pr_watch` (review feedback and conflicts wake the thread),
//! `auto_merge` ("Merge when checks pass"), `work_on_pr` (a thread on an
//! existing PR's branch), `issues` (a thread from a GitHub issue) and
//! `github_store` (their table); `commit`/`commit_msg` (the Commit button:
//! Dossier commits the worktree with a model-written message);
//! `preview`/`preview_parse` (Vercel preview links for agent branches),
//! `handoff` (per-repo history of finished runs), `mail_auto` (mail
//! automations: matching emails go to a long-lived agent thread),
//! `dependabot` (the weekly Dependabot check across the owner's GitHub repos)
//! `ci_watch` (failed GitHub Actions runs go to a per-repo "CI" thread),
//! `help` (the `request_help` MCP tool: agents ask Dossier or the owner for
//! what the sandbox blocks) and `local_preview` (one dev server at a time,
//! run from a thread's worktree outside the sandbox); `schedules`
//! (scheduled prompts per repository, delivered through `inbox`); `terminal`
//! (the thread page's terminal: the owner's own shell in the worktree,
//! unsandboxed); `files` (the thread page's Files tab: the worktree tree
//! and a read-only viewer) and `control` (the opt-in loopback API, MCP
//! server and `dossier` shell CLI for outside scripts).

pub mod activity;
pub mod agent_cache;
pub mod agent_env;
pub mod auto_merge;
pub mod auto_pull;
pub mod branches;
pub mod checkpoints;
pub mod cleanup;
pub mod ci;
pub mod ci_watch;
pub mod commit;
pub mod commit_msg;
pub mod compose;
pub mod context_usage;
pub mod composer;
pub mod control;
pub mod dependabot;
pub mod diff;
pub mod diff_sources;
pub mod driver;
pub mod driver_cli;
pub mod driver_guard;
pub mod event_cap;
pub mod files;
pub mod fork;
pub mod gh;
pub mod git;
pub mod github_store;
pub mod guard;
pub mod handoff;
pub mod handoff_format;
pub mod help;
pub mod hooks_http;
pub mod hooks_install;
pub mod inbox;
pub mod issues;
pub mod items;
pub mod items_store;
pub mod lifecycle;
pub mod local_preview;
pub mod mail_auto;
pub mod merge_store;
pub mod migrations;
pub mod model;
pub mod path_guard;
pub mod path_guard_bash;
#[cfg(test)]
pub mod path_guard_fixture;
pub mod path_guard_shell;
pub mod path_hook;
pub mod path_hook_check;
pub mod permission_answers;
pub mod policy;
pub mod pr;
pub mod pr_format;
pub mod pr_watch;
pub mod preview;
pub mod preview_parse;
pub mod queries;
pub mod remote;
pub mod repo_lifecycle;
pub mod repos;
pub mod retention;
pub mod rewind;
pub mod rewind_note;
pub mod routing;
pub mod runs;
pub mod sandbox;
pub mod schedules;
pub mod search;
pub mod settle;
pub mod side;
pub mod state;
pub mod store;
pub mod stream;
pub mod supervisor;
pub mod terminal;
pub mod thread_title;
pub mod threads;
pub mod transcript_upgrade;
pub mod transcript_vacuum;
pub mod usage;
pub mod usage_report;
pub mod usage_report_store;
pub mod usage_store;
#[cfg(test)]
pub mod testkit;
pub mod work_on_pr;
pub mod worktrees;

use std::sync::Mutex;

use tauri::{AppHandle, Manager};

use crate::core::db::{Db, Migration};
use crate::core::error::AppResult;

pub const MIGRATIONS: &[Migration] = migrations::MIGRATIONS;


/// Managed by Tauri next to `AppState`; holds the live process tables.
pub struct AgentsState {
    pub app: AppHandle,
    pub supervisor: supervisor::Supervisor,
    pub remote: remote::RemoteControl,
    pub prs: activity::PrCache,
    pub hooks: Mutex<Option<hooks_http::HooksInfo>>,
}

/// Called once from `lib.rs` setup after the database is migrated.
pub fn setup(app: &AppHandle, db: Db) -> AppResult<()> {
    match transcript_upgrade::run_once(&db) {
        Ok(n) => {
            if n > 0 {
                log::info!("agents: compacted {n} stored transcript line(s)");
            }
            let today = chrono::Utc::now().date_naive();
            if let Err(e) = db.with(|c| transcript_vacuum::after_upgrade(c, n, today)) {
                log::warn!("agents: vacuuming after the transcript upgrade failed: {e}");
            }
        }
        Err(e) => log::warn!("agents: compacting stored transcripts failed: {e}"),
    }
    let stale = lifecycle::recover(app, &db)?;
    if stale > 0 {
        log::warn!("agents: {stale} run(s) were live when Dossier closed; resuming or failing them");
    }
    let (supervisor, sup_inbox) = supervisor::Supervisor::new();
    let remote = remote::RemoteControl::default();
    let prs = activity::PrCache::default();
    app.manage(AgentsState {
        app: app.clone(),
        supervisor: supervisor.clone(),
        remote: remote.clone(),
        prs: prs.clone(),
        hooks: Mutex::new(None),
    });
    retention::start(db.clone());
    checkpoints::start_sweep(db.clone());
    cleanup::start(db.clone());
    let (app2, db2) = (app.clone(), db);
    tauri::async_runtime::spawn(async move {
        match hooks_http::start(app2.clone(), db2.clone()).await {
            Ok(info) => {
                log::info!("agents: hooks listener on {}", info.url());
                if let Some(st) = app2.try_state::<AgentsState>() {
                    if let Ok(mut h) = st.hooks.lock() {
                        *h = Some(info);
                    }
                }
            }
            Err(e) => log::warn!("agents: hooks listener failed: {e}"),
        }
        // Every run needs the hooks server, so runs start only once it is up
        // (or has failed, in which case runs fail with that reason).
        supervisor.run(app2.clone(), db2.clone(), sup_inbox);
        if let Err(e) = repos::seed_known(&db2).await {
            log::warn!("agents: seeding repos failed: {e}");
        }
        if let Err(e) = remote.sync(&db2).await {
            log::warn!("agents: remote-control sync failed: {e}");
        }
        mail_auto::setup(app2.clone(), db2.clone()).await;
        dependabot::start(app2.clone(), db2.clone());
        schedules::start(app2.clone(), db2.clone());
        settle::start(app2.clone(), db2.clone());
        ci_watch::start(app2.clone(), db2.clone());
        help::start(app2.clone(), db2.clone());
        control::setup(app2.clone(), db2.clone());
        remote::start_poller(app2.clone(), db2.clone(), prs);
        ci::start_poller(app2, db2);
    });
    Ok(())
}

/// Stop child processes on app exit.
pub fn shutdown(app: &AppHandle) {
    if let Some(st) = app.try_state::<AgentsState>() {
        st.supervisor.stop_all();
        st.remote.stop_all();
    }
    local_preview::shutdown();
    terminal::shutdown();
}
