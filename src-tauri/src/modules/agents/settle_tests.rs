use chrono::{DateTime, Duration, TimeZone, Utc};
use rusqlite::{params, Connection};

use super::*;
use crate::core::error::AppError;
use crate::modules::agents::lifecycle::{queue_run, settle_thread_sync, snooze_sync, transition_sync, unsettle_thread_sync, wake_due_sync, wake_sync};
use crate::modules::agents::state::RunState;
use crate::modules::agents::{merge_store, store, testkit};

fn at(h: u32, m: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 29, h, m, 0).unwrap()
}

fn updated_at(c: &Connection, id: &str) -> String {
    c.query_row("SELECT updated_at FROM agents_threads WHERE id = ?1", [id], |r| r.get(0)).unwrap()
}

fn finish_runs(c: &Connection, id: &str) -> AppResult<()> {
    let run = store::get_thread(c, id)?.last_run_id.expect("a run");
    for s in [RunState::Starting, RunState::Working, RunState::Done] {
        transition_sync(c, run, s, None)?;
    }
    Ok(())
}

#[test]
fn settling_keeps_the_list_order_and_a_new_run_reopens_it() {
    let db = crate::modules::test_db();
    db.with(|c| {
        testkit::repo_and_thread(c)?;
        c.execute("UPDATE agents_threads SET updated_at = 'then' WHERE id = 't1'", [])?;
        settle_thread_sync(c, "t1", SettleReason::Owner, at(10, 0))?;
        let t = store::get_thread(c, "t1")?;
        assert_eq!((t.settled_at.as_deref(), t.settle_reason.as_deref()), (Some("2026-11-29T10:00:00.000Z"), Some("owner")));
        assert_eq!(t.updated_at, "then", "settling isn't activity");

        queue_run(c, "t1", "one more thing")?;
        let t = store::get_thread(c, "t1")?;
        assert_eq!((t.settled_at, t.settle_reason), (None, None), "a new run reopens a settled thread");
        assert!(matches!(settle_thread_sync(c, "t1", SettleReason::Owner, at(10, 1)), Err(AppError::Conflict(_))), "not while a run waits");
        finish_runs(c, "t1")?;
        settle_thread_sync(c, "t1", SettleReason::Owner, at(10, 2))?;

        c.execute("UPDATE agents_threads SET updated_at = 'then' WHERE id = 't1'", [])?;
        unsettle_thread_sync(c, "t1", at(11, 0))?;
        let t = store::get_thread(c, "t1")?;
        assert_eq!(t.settled_at, None);
        assert_eq!(t.updated_at, "2026-11-29T11:00:00.000Z", "un-settling is activity, so the idle rule starts over");
        unsettle_thread_sync(c, "t1", at(12, 0))?;
        assert_eq!(updated_at(c, "t1"), "2026-11-29T11:00:00.000Z", "un-settling an unsettled thread changes nothing");
        assert!(matches!(settle_thread_sync(c, "nope", SettleReason::Owner, at(10, 0)), Err(AppError::NotFound(_))));
        Ok(())
    })
    .unwrap();
}

#[test]
fn archived_threads_and_side_chats_are_never_settled_or_snoozed() {
    let db = crate::modules::test_db();
    db.with(|c| {
        testkit::repo(c, "r", None)?;
        testkit::Thread { id: "arch", archived: true, ..Default::default() }.insert(c)?;
        testkit::Thread { id: "side", ..Default::default() }.insert(c)?;
        c.execute("UPDATE agents_threads SET side_of_thread_id = 'arch' WHERE id = 'side'", [])?;
        for id in ["arch", "side"] {
            assert!(matches!(settle_thread_sync(c, id, SettleReason::Owner, at(10, 0)), Err(AppError::Invalid(_))), "{id}");
            assert!(matches!(snooze_sync(c, id, at(12, 0), at(10, 0)), Err(AppError::Invalid(_))), "{id}");
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_snooze_hides_until_it_runs_out_then_wakes_with_a_marker() {
    let db = crate::modules::test_db();
    db.with(|c| {
        testkit::repo_and_thread(c)?;
        assert!(matches!(snooze_sync(c, "t1", at(9, 0), at(10, 0)), Err(AppError::Invalid(_))), "not in the past");
        assert!(matches!(snooze_sync(c, "t1", at(10, 0), at(10, 0)), Err(AppError::Invalid(_))), "not now");
        assert!(matches!(snooze_sync(c, "t1", at(10, 0) + Duration::days(400), at(10, 0)), Err(AppError::Invalid(_))), "at most a year");

        settle_thread_sync(c, "t1", SettleReason::Owner, at(9, 0))?;
        c.execute("UPDATE agents_threads SET updated_at = 'then' WHERE id = 't1'", [])?;
        snooze_sync(c, "t1", at(20, 0), at(10, 0))?;
        let t = store::get_thread(c, "t1")?;
        assert_eq!(t.snoozed_until.as_deref(), Some("2026-11-29T20:00:00.000Z"));
        assert_eq!(t.settled_at, None, "snoozing takes it out of Settled");
        assert_eq!(t.updated_at, "then");
        assert!(lifecycle::is_snoozed(c, "t1", at(19, 59))?);
        assert!(!lifecycle::is_snoozed(c, "t1", at(20, 0))?, "muting ends when the snooze is due, before the wake job ran");
        assert!(!lifecycle::is_snoozed(c, "nope", at(10, 0))?);

        assert!(wake_due_sync(c, at(19, 59))?.is_empty());
        let woke = wake_due_sync(c, at(20, 1))?;
        assert_eq!(woke.iter().map(|w| w.thread_id.as_str()).collect::<Vec<_>>(), ["t1"]);
        let t = store::get_thread(c, "t1")?;
        assert_eq!((t.snoozed_until, t.woke_at.as_deref()), (None, Some("2026-11-29T20:00:00.000Z")));
        assert_eq!(t.updated_at, "2026-11-29T20:01:00.000Z", "it comes back at the top");
        assert!(wake_due_sync(c, at(21, 0))?.is_empty(), "wakes once");

        c.execute("UPDATE agents_threads SET updated_at = 'then' WHERE id = 't1'", [])?;
        wake_sync(c, "t1", at(21, 0))?;
        let t = store::get_thread(c, "t1")?;
        assert_eq!((t.woke_at, t.updated_at.as_str()), (None, "then"), "opening a woken thread only clears the marker");
        Ok(())
    })
    .unwrap();
}

#[test]
fn wake_now_and_settling_end_a_snooze_and_a_run_clears_the_marker() {
    let db = crate::modules::test_db();
    db.with(|c| {
        testkit::repo_and_thread(c)?;
        snooze_sync(c, "t1", at(20, 0), at(10, 0))?;
        wake_sync(c, "t1", at(11, 0))?;
        let t = store::get_thread(c, "t1")?;
        assert_eq!((t.snoozed_until, t.woke_at, t.updated_at.as_str()), (None, None, "2026-11-29T11:00:00.000Z"));

        snooze_sync(c, "t1", at(20, 0), at(11, 0))?;
        settle_thread_sync(c, "t1", SettleReason::Owner, at(12, 0))?;
        assert_eq!(store::get_thread(c, "t1")?.snoozed_until, None, "settling ends the snooze");

        unsettle_thread_sync(c, "t1", at(12, 1))?;
        snooze_sync(c, "t1", at(13, 0), at(12, 1))?;
        queue_run(c, "t1", "work while snoozed")?;
        assert!(store::get_thread(c, "t1")?.snoozed_until.is_some(), "a run doesn't end a snooze; it works in the background");
        wake_due_sync(c, at(13, 5))?;
        assert!(store::get_thread(c, "t1")?.woke_at.is_some());
        finish_runs(c, "t1")?;
        queue_run(c, "t1", "next")?;
        assert_eq!(store::get_thread(c, "t1")?.woke_at, None, "a new run clears the woke marker");
        Ok(())
    })
    .unwrap();
}

fn facts() -> SettleFacts {
    SettleFacts { last_activity: Some(at(10, 0) - Duration::days(IDLE_DAYS)), ..Default::default() }
}

#[test]
fn auto_settle_rules() {
    let now = at(10, 0);
    assert_eq!(auto_settle_reason(&facts(), now), Some(SettleReason::Idle), "exactly 7 days idle");
    let fresh = SettleFacts { last_activity: Some(now - Duration::days(IDLE_DAYS) + Duration::minutes(1)), ..Default::default() };
    assert_eq!(auto_settle_reason(&fresh, now), None);
    assert_eq!(auto_settle_reason(&SettleFacts::default(), now), None, "unknown activity never counts as idle");
    let merged = SettleFacts { pr_merged: true, last_activity: Some(now), ..Default::default() };
    assert_eq!(auto_settle_reason(&merged, now), Some(SettleReason::Merged), "a merged PR settles at once");
    for blocked in [
        SettleFacts { active_run: true, ..facts() },
        SettleFacts { needs_you: true, ..facts() },
        SettleFacts { open_help: true, ..facts() },
        SettleFacts { snoozed: true, ..facts() },
        SettleFacts { active_run: true, pr_merged: true, ..facts() },
        SettleFacts { standing: true, last_activity: Some(now - Duration::days(365)), ..facts() },
    ] {
        assert_eq!(auto_settle_reason(&blocked, now), None, "{blocked:?}");
    }
}

#[test]
fn due_picks_idle_and_merged_threads_and_skips_the_rest() {
    let db = crate::modules::test_db();
    db.with(|c| {
        testkit::repo(c, "r", None)?;
        let old = "2026-11-01T00:00:00.000Z";
        for (id, archived) in [("idle", false), ("recent", false), ("merged", false), ("busy", false), ("arch", true), ("side", false), ("done", false), ("snoozed", false)] {
            testkit::Thread { id, archived, worktree: "/tmp/wt-x", ..Default::default() }.insert(c)?;
            c.execute("UPDATE agents_threads SET updated_at = ?2 WHERE id = ?1", params![id, old])?;
        }
        c.execute("UPDATE agents_threads SET updated_at = '2026-11-28T00:00:00.000Z' WHERE id IN ('recent', 'merged')", [])?;
        c.execute("UPDATE agents_threads SET side_of_thread_id = 'idle' WHERE id = 'side'", [])?;
        merge_store::set_pr(c, "merged", 7, "https://github.com/o/r/pull/7")?;
        merge_store::set_pr_state(c, "merged", "merged")?;
        queue_run(c, "busy", "go")?;
        c.execute("UPDATE agents_runs SET created_at = ?1", [old])?;
        c.execute("UPDATE agents_threads SET updated_at = ?1 WHERE id = 'busy'", [old])?;
        settle_thread_sync(c, "done", SettleReason::Owner, at(9, 0))?;
        snooze_sync(c, "snoozed", at(20, 0), at(9, 0))?;

        let mut picked = due(c, at(10, 0))?;
        picked.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(picked, vec![("idle".to_string(), SettleReason::Idle), ("merged".to_string(), SettleReason::Merged)]);

        // Standing automation threads stay however quiet; the owner can still settle them.
        testkit::Thread { id: "mail", worktree: "/tmp/wt-x", ..Default::default() }.insert(c)?;
        c.execute("UPDATE agents_threads SET updated_at = ?2 WHERE id = ?1", params!["mail", "2025-01-01T00:00:00.000Z"])?;
        c.execute("INSERT INTO agents_standing_threads(kind, owner_id, repo_id, thread_id) VALUES ('mail', 3, 1, 'mail')", [])?;
        let picked: Vec<String> = due(c, at(10, 0))?.into_iter().map(|p| p.0).collect();
        assert!(!picked.contains(&"mail".to_string()), "never auto-settled");
        settle_thread_sync(c, "mail", SettleReason::Owner, at(9, 30))?;
        assert!(store::get_thread(c, "mail")?.settled_at.is_some(), "settling by hand still works");

        // A recent run counts as activity even when the thread row is old.
        c.execute(
            "INSERT INTO agents_runs(thread_id, prompt, state, created_at, ended_at) VALUES ('idle', 'p', 'done', ?1, '2026-11-28T00:00:00.000Z')",
            [old],
        )?;
        let picked: Vec<String> = due(c, at(10, 0))?.into_iter().map(|p| p.0).collect();
        assert_eq!(picked, ["merged"]);
        Ok(())
    })
    .unwrap();
}
