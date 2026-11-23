use rusqlite::{params, Connection};

use super::runs::{resume_nudge, resume_text, waiting_run, RESTART_RESUME_PROMPT};
use super::*;
use crate::modules::agents::state::ThreadState;
use crate::core::db::Db;
use crate::modules::agents::queries::{active_runs, ensure_inactive, Scope};
use crate::modules::agents::routing;
use crate::modules::agents::state::RunState;
use crate::modules::agents::store::{get_run, get_thread};
use crate::modules::agents::usage::RESUME_PROMPT;

fn db() -> Db {
    let db = crate::modules::test_db();
    db.with(|c| {
        c.execute("INSERT INTO agents_repos(name, path) VALUES ('r', '/r')", [])?;
        crate::modules::agents::testkit::Thread { worktree: "/w", permission_mode: "auto", ..Default::default() }.insert(c)?;
        Ok(())
    })
    .unwrap();
    db
}

fn queue(c: &Connection, prompt: &str) -> AppResult<i64> {
    Ok(queue_run(c, "t1", prompt)?.run_id)
}

fn start(c: &Connection, run: i64) -> AppResult<()> {
    transition_sync(c, run, RunState::Starting, None)?;
    transition_sync(c, run, RunState::Working, None)?;
    Ok(())
}

fn usage_pause(note: &str) -> Pause<'_> {
    Pause { reason: PauseReason::Usage, resume_at: 100, note }
}

#[test]
fn transitions_follow_state_machine() {
    db().with(|c| {
        let id = queue(c, "do it")?;
        assert!(transition_sync(c, id, RunState::Working, None)?.is_none());
        assert!(transition_sync(c, id, RunState::Starting, None)?.is_some());
        assert!(transition_sync(c, id, RunState::Working, None)?.is_some());
        assert!(transition_sync(c, id, RunState::NeedsYou, None)?.is_some());
        let done = transition_sync(c, id, RunState::Done, None)?;
        assert_eq!(done, Some(ThreadUpdated { thread_id: "t1".into(), run_id: id, state: ThreadState::Done }));
        assert!(transition_sync(c, id, RunState::Working, None)?.is_none());
        let run = get_run(c, id)?;
        assert_eq!(run.state, RunState::Done);
        assert!(run.ended_at.is_some());
        assert_eq!(get_thread(c, "t1")?.state, ThreadState::Done);
        Ok(())
    })
    .unwrap();
}

#[test]
fn permission_prompts_move_the_run_and_expire_when_it_ends() {
    db().with(|c| {
        let id = queue(c, "x")?;
        start(c, id)?;
        assert_eq!(ask_sync(c, id, "req1", "Bash", "{}", None, None)?.map(|u| u.state), Some(ThreadState::NeedsYou));
        let state = |c: &Connection, rid: &str| {
            c.query_row("SELECT state FROM agents_permission_requests WHERE request_id = ?1", [rid], |r| r.get::<_, String>(0))
        };
        assert_eq!(pending_permissions(c, "t1")?.len(), 1);
        ask_sync(c, id, "req2", "Edit", "{}", None, None)?;
        assert_eq!(claim_sync(c, "req1", true, None)?, (id, "t1".to_string()));
        assert!(claim_sync(c, "req1", false, None).is_err(), "a second answer finds nothing pending");
        assert_eq!(state(c, "req1")?, PermState::Allowed.as_str());
        assert_eq!(settle_sync(c, id)?, None, "req2 still waits");
        assert_eq!(get_run(c, id)?.state, RunState::NeedsYou);
        transition_sync(c, id, RunState::Cancelled, None)?;
        assert_eq!(state(c, "req2")?, PermState::Expired.as_str());
        assert!(pending_permissions(c, "t1")?.is_empty());
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_prompt_from_a_subagent_is_labelled_with_its_description() {
    use crate::modules::agents::{items::fold_raw, items_store};
    db().with(|c| {
        let id = queue(c, "x")?;
        start(c, id)?;
        let task = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_task","name":"Task","input":{"description":"Fix the flaky test","prompt":"go"}}]},"parent_tool_use_id":null}"#;
        let sub = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_sub","name":"Bash","input":{"command":"rm x"}}]},"parent_tool_use_id":"toolu_task"}"#;
        items_store::apply(c, id, &fold_raw(1, "assistant", None, task))?;
        items_store::apply(c, id, &fold_raw(2, "assistant", None, sub))?;
        ask_sync(c, id, "req1", "Bash", r#"{"command":"rm x"}"#, None, Some("toolu_sub"))?;
        ask_sync(c, id, "req2", "Bash", "{}", None, Some("toolu_task"))?;
        ask_sync(c, id, "req3", "Bash", "{}", None, None)?;
        let listed = pending_permissions(c, "t1")?;
        assert_eq!(listed[0].subagent.as_deref(), Some("Fix the flaky test"));
        assert_eq!(listed[0].tool_use_id.as_deref(), Some("toolu_sub"));
        assert_eq!(listed[1].subagent, None, "the main agent's own call");
        assert_eq!(listed[2].subagent, None);
        Ok(())
    })
    .unwrap();
}

#[test]
fn session_rules_are_kept_with_the_pending_prompt() {
    db().with(|c| {
        let id = queue(c, "x")?;
        start(c, id)?;
        let rules = r#"[{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"npm test:*"}],"behavior":"allow","destination":"session"}]"#;
        ask_sync(c, id, "req1", "Bash", r#"{"command":"npm test"}"#, Some(rules), None)?;
        ask_sync(c, id, "req2", "Bash", "{}", None, None)?;
        let listed = pending_permissions(c, "t1")?;
        assert_eq!(listed[0].suggestions_json.as_deref(), Some(rules));
        assert_eq!(listed[1].suggestions_json, None);
        assert_eq!(session_rules_sync(c, "req1")?, (r#"{"command":"npm test"}"#.to_string(), Some(rules.to_string())));
        claim_sync(c, "req1", true, None)?;
        assert!(session_rules_sync(c, "req1").is_err(), "an answered prompt has no rules to send");
        Ok(())
    })
    .unwrap();
}

#[test]
fn an_answered_run_works_again() {
    db().with(|c| {
        let id = queue(c, "x")?;
        start(c, id)?;
        ask_sync(c, id, "req1", "Bash", "{}", None, None)?;
        claim_sync(c, "req1", false, Some("no"))?;
        assert_eq!(settle_sync(c, id)?.map(|u| u.state), Some(ThreadState::Working));
        Ok(())
    })
    .unwrap();
}

#[test]
fn stale_runs_resume_after_restart_unless_looping() {
    db().with(|c| {
        let id = queue(c, "x")?;
        transition_sync(c, id, RunState::Starting, None)?;
        ask_sync(c, id, "req1", "Bash", "{}", None, None)?;
        assert_eq!(recover_after_restart(c)?.len(), 1);
        let run = get_run(c, id)?;
        assert_eq!(run.state, RunState::PausedLimit, "an interrupted run resumes after launch");
        assert_eq!(paused_reason(c, "t1")?, Some(PauseReason::Restart));
        assert!(run.error.as_deref().unwrap_or("").contains("restarted"));
        let perm: String = c.query_row("SELECT state FROM agents_permission_requests WHERE request_id = 'req1'", [], |r| r.get(0))?;
        assert_eq!(perm, PermState::Denied.as_str());

        let queued = queue(c, "y")?;
        assert!(recover_after_restart(c)?.is_empty(), "queued runs stay queued");
        assert_eq!(get_run(c, queued)?.state, RunState::Queued);

        let looping = queue(c, "z")?;
        transition_sync(c, looping, RunState::Starting, None)?;
        c.execute("UPDATE agents_runs SET pauses = ?2 WHERE id = ?1", params![looping, MAX_RESTART_RESUMES])?;
        assert_eq!(recover_after_restart(c)?.len(), 1);
        assert_eq!(get_run(c, looping)?.error.as_deref(), Some("app closed during run"));
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_restart_pause_keeps_run_anyway_and_a_usage_pause_clears_it() {
    db().with(|c| {
        let id = queue(c, "x")?;
        start(c, id)?;
        c.execute("UPDATE agents_runs SET usage_override = 1 WHERE id = ?1", [id])?;
        pause_sync(c, id, &Pause { reason: PauseReason::Restart, resume_at: 5, note: "restart" })?;
        assert!(get_run(c, id)?.usage_override);
        requeue_sync(c, id)?;
        start(c, id)?;
        pause_sync(c, id, &usage_pause("limit"))?;
        assert!(!get_run(c, id)?.usage_override);
        assert_eq!(paused_reason(c, "t1")?, Some(PauseReason::Usage));
        Ok(())
    })
    .unwrap();
}

#[test]
fn runs_record_routed_model() {
    db().with(|c| {
        c.execute("UPDATE agents_threads SET model = 'auto' WHERE id = 't1'", [])?;
        let a = queue(c, "Why does the app crash on launch?")?;
        let run = get_run(c, a)?;
        assert_eq!(run.model.as_deref(), Some(routing::FABLE_ID));
        assert_eq!(run.model_reason.as_deref(), Some("looks like diagnosis"));
        let b = queue(c, "ok, ship it")?;
        assert_eq!(get_run(c, b)?.model.as_deref(), Some(routing::FABLE_ID));
        c.execute("UPDATE agents_threads SET model = 'opus' WHERE id = 't1'", [])?;
        let d = queue(c, "debug it")?;
        assert_eq!(get_run(c, d)?.model.as_deref(), Some(routing::OPUS_ID));
        Ok(())
    })
    .unwrap();
}

#[test]
fn text_appended_to_a_resumed_run_reaches_the_agent() {
    db().with(|c| {
        let run = queue(c, "first")?;
        assert_eq!(launch_prompt(c, run, false)?, ("first".to_string(), false));
        c.execute("UPDATE agents_runs SET pauses = 1, prompt = prompt || '\n\n---\n\nCI failed on main' WHERE id = ?1", [run])?;
        let (text, resume) = launch_prompt(c, run, true)?;
        assert!(resume);
        assert!(text.starts_with(RESUME_PROMPT) && text.ends_with("CI failed on main"), "{text}");
        assert_eq!(launch_prompt(c, run, true)?.0, RESUME_PROMPT, "nothing new the second time");
        Ok(())
    })
    .unwrap();
}

#[test]
fn older_runs_without_a_record_resume_with_the_nudge() {
    assert_eq!(resume_text(RESUME_PROMPT, "whole prompt", None), RESUME_PROMPT);
    assert_eq!(resume_text(RESUME_PROMPT, "ab", Some(99)), RESUME_PROMPT);
}

#[test]
fn the_nudge_follows_the_pause_reason() {
    assert_eq!(resume_nudge(PauseReason::Usage), RESUME_PROMPT);
    assert_eq!(resume_nudge(PauseReason::Restart), RESTART_RESUME_PROMPT);
    assert!(RESTART_RESUME_PROMPT.contains("restarted") && RESTART_RESUME_PROMPT.contains("didn't already take effect"));
}

#[test]
fn a_run_resumed_after_a_restart_is_told_to_check_before_repeating() {
    db().with(|c| {
        let run = queue(c, "first")?;
        start(c, run)?;
        launch_prompt(c, run, false)?;
        recover_after_restart(c)?;
        requeue_sync(c, run)?;
        assert_eq!(get_run(c, run)?.state, RunState::Queued);
        assert_eq!(launch_prompt(c, run, true)?.0, RESTART_RESUME_PROMPT);
        transition_sync(c, run, RunState::Cancelled, None)?;

        let other = queue(c, "second")?;
        start(c, other)?;
        launch_prompt(c, other, false)?;
        pause_sync(c, other, &Pause { reason: PauseReason::Usage, resume_at: 1, note: "limit" })?;
        requeue_sync(c, other)?;
        assert_eq!(launch_prompt(c, other, true)?.0, RESUME_PROMPT, "a usage pause keeps the plain nudge");
        Ok(())
    })
    .unwrap();
}

#[test]
fn paused_and_queued_runs_count_as_active() {
    db().with(|c| {
        assert_eq!(active_runs(c, Scope::Thread("t1"))?, 0);
        let run = queue(c, "x")?;
        transition_sync(c, run, RunState::Starting, None)?;
        assert_eq!(pause_sync(c, run, &usage_pause("paused"))?.map(|u| u.thread_id).as_deref(), Some("t1"));
        assert_eq!(active_runs(c, Scope::Worktree("/w"))?, 1);
        assert_eq!(active_runs(c, Scope::Repo(1))?, 1);
        assert!(ensure_inactive(c, Scope::Thread("t1"), "busy").is_err());
        assert_eq!(paused_reason(c, "t1")?, Some(PauseReason::Usage));
        transition_sync(c, run, RunState::Cancelled, None)?;
        assert!(ensure_inactive(c, Scope::Thread("t1"), "busy").is_ok());
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_refused_pause_changes_nothing() {
    db().with(|c| {
        let run = queue(c, "x")?;
        transition_sync(c, run, RunState::Cancelled, None)?;
        assert_eq!(pause_sync(c, run, &usage_pause("paused"))?, None);
        let pauses: i64 = c.query_row("SELECT pauses FROM agents_runs WHERE id = ?1", [run], |r| r.get(0))?;
        assert_eq!(pauses, 0);
        assert_eq!(requeue_sync(c, run)?, None);
        Ok(())
    })
    .unwrap();
}

#[test]
fn run_anyway_requeues_a_paused_run_past_the_guard() {
    db().with(|c| {
        assert!(run_anyway_sync(c, "t1").is_err(), "nothing waits");
        let run = queue(c, "x")?;
        start(c, run)?;
        pause_sync(c, run, &usage_pause("paused"))?;
        assert_eq!(waiting_run(c, "t1")?, Some((run, RunState::PausedLimit)));
        let (id, moved) = run_anyway_sync(c, "t1")?;
        assert_eq!((id, moved.map(|u| u.state)), (run, Some(ThreadState::Queued)));
        assert!(get_run(c, run)?.usage_override);
        Ok(())
    })
    .unwrap();
}

#[test]
fn stopping_a_thread_cancels_its_waiting_run() {
    db().with(|c| {
        assert!(cancel_pending_sync(c, "t1").is_err(), "nothing waits");
        let run = queue(c, "x")?;
        let moved = cancel_pending_sync(c, "t1")?;
        assert_eq!(moved.map(|u| u.state), Some(ThreadState::Cancelled), "the stop is announced");
        assert_eq!(get_run(c, run)?.error.as_deref(), Some("cancelled before start"));
        Ok(())
    })
    .unwrap();
}

#[test]
fn starting_and_following_up_announce_the_queued_run() {
    let db = crate::modules::test_db();
    db.with(|c| {
        crate::modules::agents::testkit::repo(c, "r", None)?;
        let t = NewThread {
            id: "n1".into(),
            repo_id: 1,
            title: "New".into(),
            branch: "dossier/new".into(),
            worktree_path: "/tmp/new".into(),
            base_ref: "main".into(),
            session_id: "s".into(),
            model: routing::ModelChoice::Opus,
            permission_mode: "auto".into(),
            title_source: "prompt",
            effort: Some("high".into()),
            images: vec![".dossier/attachments/a-shot.png".into()],
            lineage: Default::default(),
        };
        let (thread, changed) = create_sync(c, &t, "go")?;
        assert_eq!(thread.effort.as_deref(), Some("high"));
        assert_eq!(crate::modules::agents::store::get_run(c, changed.run_id)?.images, vec![".dossier/attachments/a-shot.png".to_string()]);
        assert_eq!((thread.state, changed.state), (ThreadState::Queued, ThreadState::Queued));
        assert_eq!(Some(changed.run_id), thread.last_run_id);
        assert!(matches!(queue_follow_up_sync(c, "n1", "more", &[]), Err(AppError::Conflict(_))), "a run already waits");
        transition_sync(c, changed.run_id, RunState::Cancelled, None)?;
        let (thread, again) = queue_follow_up_sync(c, "n1", "more", &[])?;
        assert_eq!((thread.state, Some(again.run_id)), (ThreadState::Queued, thread.last_run_id));
        Ok(())
    })
    .unwrap();
}

#[test]
fn appending_reaches_only_queued_runs() {
    db().with(|c| {
        let run = queue(c, "first")?;
        assert_eq!(append_to_queued(c, run, "second")?.map(|u| u.run_id), Some(run));
        let prompt: String = c.query_row("SELECT prompt FROM agents_runs WHERE id = ?1", [run], |r| r.get(0))?;
        assert_eq!(prompt, "first\n\n---\n\nsecond");
        start(c, run)?;
        assert_eq!(append_to_queued(c, run, "third")?, None);
        Ok(())
    })
    .unwrap();
}

#[test]
fn archiving_waits_for_the_queue_and_merging_archives() {
    db().with(|c| {
        let run = queue(c, "x")?;
        assert!(set_archived_sync(c, "t1", true).is_err());
        transition_sync(c, run, RunState::Cancelled, None)?;
        assert_eq!(set_archived_sync(c, "t1", true)?.state, ThreadState::Cancelled);
        assert!(get_thread(c, "t1")?.archived);
        set_archived_sync(c, "t1", false)?;
        merged_sync(c, "t1")?;
        assert!(get_thread(c, "t1")?.archived);
        assert!(set_archived_sync(c, "nope", false).is_err());
        Ok(())
    })
    .unwrap();
}
