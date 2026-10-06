//! Database access shared by the driver, supervisor and commands: rows by
//! id, events, results and summaries. Lifecycle state (run and thread state,
//! pauses, archiving, permission prompts) is written only by `lifecycle`.

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::core::error::{AppError, AppResult};

use super::model::{repo_from_row, run_from_row, thread_from_row, Repo, Run, Summary, Thread, REPO_COLS, RUN_COLS, THREAD_SELECT};
use super::routing::{self, ModelChoice, Route};
use super::state::RunState;
use super::stream::ResultInfo;

/// A run is waiting on the user.
#[derive(Serialize, Clone, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "agents://needs-you")]
#[serde(rename_all = "camelCase")]
pub struct NeedsYou {
    pub thread_id: String,
    pub run_id: i64,
    pub request_id: String,
    pub tool_name: String,
}

pub fn get_thread(c: &Connection, id: &str) -> AppResult<Thread> {
    c.query_row(&format!("{THREAD_SELECT} WHERE t.id = ?1"), [id], thread_from_row)
        .optional()?
        .ok_or_else(|| AppError::not_found("thread"))
}

pub fn get_repo(c: &Connection, id: i64) -> AppResult<Repo> {
    c.query_row(&format!("SELECT {REPO_COLS} FROM agents_repos WHERE id = ?1"), [id], repo_from_row)
        .optional()?
        .ok_or_else(|| AppError::not_found("repository"))
}

pub fn get_run(c: &Connection, id: i64) -> AppResult<Run> {
    c.query_row(&format!("SELECT {RUN_COLS} FROM agents_runs WHERE id = ?1"), [id], run_from_row)
        .optional()?
        .ok_or_else(|| AppError::not_found("run"))
}

/// Route a prompt for a thread: its model choice plus the last run's model
/// (an Auto follow-up keeps it unless the prompt signals hard work).
pub fn route_for(c: &Connection, thread_id: &str, prompt: &str) -> AppResult<Route> {
    let choice: ModelChoice = c
        .query_row("SELECT model FROM agents_threads WHERE id = ?1", [thread_id], |r| r.get(0))
        .optional()?
        .ok_or_else(|| AppError::not_found("thread"))?;
    let previous: Option<String> = c
        .query_row(
            "SELECT model FROM agents_runs WHERE thread_id = ?1 AND model IS NOT NULL ORDER BY id DESC LIMIT 1",
            [thread_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(routing::route(choice, prompt, previous.as_deref()))
}

/// Has this thread's session ever been initialised by the CLI? Decides
/// `--session-id` versus `--resume`.
pub fn session_started(c: &Connection, thread_id: &str) -> AppResult<bool> {
    // Only runs since the last `/clear` count: an older session is not resumed.
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM agents_events e JOIN agents_runs r ON r.id = e.run_id
          WHERE r.thread_id = ?1 AND e.kind = 'system' AND e.subtype = 'init'
            AND r.id >= COALESCE((SELECT MAX(id) FROM agents_runs WHERE thread_id = ?1 AND new_session = 1), 0))",
        [thread_id],
        |r| r.get::<_, i64>(0),
    )? != 0)
}

/// A `/clear` run launching for the first time gets a fresh session id, so
/// the CLI starts a new session (`--session-id`) instead of resuming. True
/// when it did; a paused `/clear` run that already began resumes its own.
pub fn begin_new_session(c: &Connection, run_id: i64) -> AppResult<bool> {
    let (thread_id, new_session, began): (String, i64, i64) = c.query_row(
        "SELECT r.thread_id, r.new_session, EXISTS(SELECT 1 FROM agents_events e WHERE e.run_id = r.id AND e.kind = 'system' AND e.subtype = 'init')
         FROM agents_runs r WHERE r.id = ?1",
        [run_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    if new_session == 0 || began != 0 {
        return Ok(false);
    }
    set_session_id(c, &thread_id, &uuid::Uuid::new_v4().to_string())?;
    Ok(true)
}

/// The session id the CLI reported for the thread (or a `/clear` run's new
/// one). Either way the thread has its own session now, so a fork source
/// still pending is dropped and later launches never fork again.
pub fn set_session_id(c: &Connection, thread_id: &str, session_id: &str) -> AppResult<()> {
    c.execute("UPDATE agents_threads SET session_id = ?2, fork_session_id = NULL WHERE id = ?1", params![thread_id, session_id])?;
    Ok(())
}

pub fn insert_event(c: &Connection, run_id: i64, seq: i64, kind: &str, subtype: Option<&str>, json: &str) -> AppResult<()> {
    c.execute(
        "INSERT INTO agents_events(run_id, seq, kind, subtype, json) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![run_id, seq, kind, subtype, json],
    )?;
    Ok(())
}

pub fn record_result(c: &Connection, run_id: i64, r: &ResultInfo, exit_code: Option<i64>) -> AppResult<()> {
    let error = if r.is_error || r.subtype != "success" {
        let joined = r.errors.join("; ");
        Some(if joined.is_empty() { r.subtype.clone() } else { format!("{}: {joined}", r.subtype) })
    } else {
        None
    };
    c.execute(
        // Sums, because a run paused by a usage limit records one result per process.
        "UPDATE agents_runs SET
           cost_usd = CASE WHEN ?2 IS NULL THEN cost_usd ELSE COALESCE(cost_usd, 0) + ?2 END,
           num_turns = CASE WHEN ?3 IS NULL THEN num_turns ELSE COALESCE(num_turns, 0) + ?3 END,
           input_tokens = CASE WHEN ?4 IS NULL THEN input_tokens ELSE COALESCE(input_tokens, 0) + ?4 END,
           output_tokens = CASE WHEN ?5 IS NULL THEN output_tokens ELSE COALESCE(output_tokens, 0) + ?5 END,
           duration_ms = CASE WHEN ?9 IS NULL THEN duration_ms ELSE COALESCE(duration_ms, 0) + ?9 END,
           cache_read_tokens = CASE WHEN ?10 IS NULL THEN cache_read_tokens ELSE COALESCE(cache_read_tokens, 0) + ?10 END,
           cache_creation_tokens = CASE WHEN ?11 IS NULL THEN cache_creation_tokens ELSE COALESCE(cache_creation_tokens, 0) + ?11 END,
           result_text = ?6, error = COALESCE(?7, error), exit_code = COALESCE(?8, exit_code) WHERE id = ?1",
        params![
            run_id,
            r.total_cost_usd,
            r.num_turns,
            r.input_tokens,
            r.output_tokens,
            r.result,
            error,
            exit_code,
            r.duration_ms,
            r.cache_read_tokens,
            r.cache_creation_tokens
        ],
    )?;
    Ok(())
}

pub fn set_exit(c: &Connection, run_id: i64, exit_code: Option<i64>, stderr_tail: Option<&str>) -> AppResult<()> {
    c.execute(
        "UPDATE agents_runs SET exit_code = COALESCE(?2, exit_code), error = COALESCE(error, ?3) WHERE id = ?1",
        params![run_id, exit_code, stderr_tail],
    )?;
    Ok(())
}

pub fn save_summary(c: &Connection, s: &Summary) -> AppResult<()> {
    c.execute(
        "INSERT INTO agents_summaries(run_id, files_changed, insertions, deletions, numstat_json, commits_json, uncommitted_json, diff_stat)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(run_id) DO UPDATE SET files_changed = excluded.files_changed, insertions = excluded.insertions,
           deletions = excluded.deletions, numstat_json = excluded.numstat_json, commits_json = excluded.commits_json,
           uncommitted_json = excluded.uncommitted_json, diff_stat = excluded.diff_stat",
        params![
            s.run_id,
            s.files_changed,
            s.insertions,
            s.deletions,
            serde_json::to_string(&s.numstat)?,
            serde_json::to_string(&s.commits)?,
            serde_json::to_string(&s.uncommitted)?,
            s.diff_stat
        ],
    )?;
    Ok(())
}

pub fn load_summary(c: &Connection, run_id: i64) -> AppResult<Option<Summary>> {
    c.query_row(
        "SELECT files_changed, insertions, deletions, numstat_json, commits_json, uncommitted_json, diff_stat
         FROM agents_summaries WHERE run_id = ?1",
        [run_id],
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
            ))
        },
    )
    .optional()?
    .map(|(f, i, d, n, cm, u, stat)| {
        Ok(Summary {
            run_id,
            files_changed: f,
            insertions: i,
            deletions: d,
            numstat: serde_json::from_str(&n)?,
            commits: serde_json::from_str(&cm)?,
            uncommitted: serde_json::from_str(&u)?,
            diff_stat: stat,
            blocked: blocked_count(c, run_id)?,
        })
    })
    .transpose()
}

/// Tool calls the path guard refused in a run (its `guard`/`blocked` events).
pub fn blocked_count(c: &Connection, run_id: i64) -> AppResult<i64> {
    Ok(c.query_row(
        "SELECT COUNT(*) FROM agents_events WHERE run_id = ?1 AND kind = 'guard' AND subtype = 'blocked'",
        [run_id],
        |r| r.get(0),
    )?)
}

/// Oldest queued run on an open thread of an enabled repo. While the usage
/// guard holds, only runs the owner chose to "Run anyway" qualify.
pub fn next_queued(c: &Connection, usage_hold: bool) -> AppResult<Option<i64>> {
    Ok(c
        .query_row(
            "SELECT r.id FROM agents_runs r JOIN agents_threads t ON t.id = r.thread_id JOIN agents_repos p ON p.id = t.repo_id
             WHERE r.state = ?2 AND t.archived = 0 AND p.enabled = 1 AND (?1 = 0 OR r.usage_override = 1)
             ORDER BY r.id LIMIT 1",
            params![usage_hold as i64, RunState::Queued.as_str()],
            |r| r.get(0),
        )
        .optional()?)
}

/// Whether a run is waiting on time rather than on a message: queued (it may be
/// held for memory, for usage or by an archived thread or disabled repo) or
/// paused by a usage limit or a restart (it resumes when its time comes).
pub fn any_waiting(c: &Connection) -> AppResult<bool> {
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM agents_runs WHERE state IN (?1, ?2))",
        params![RunState::Queued.as_str(), RunState::PausedLimit.as_str()],
        |r| r.get(0),
    )?)
}

/// One past the highest event seq stored for a run, so a resumed run appends after it.
pub fn next_seq(c: &Connection, run_id: i64) -> AppResult<i64> {
    Ok(c.query_row("SELECT COALESCE(MAX(seq) + 1, 0) FROM agents_events WHERE run_id = ?1", [run_id], |r| r.get(0))?)
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::Db;

    fn queue(c: &Connection, prompt: &str) -> AppResult<i64> {
        Ok(crate::modules::agents::lifecycle::queue_run(c, "t1", prompt)?.run_id)
    }

    fn db() -> Db {
        let db = crate::modules::test_db();
        db.with(|c| {
            crate::modules::agents::testkit::repo_and_thread(c)?;
            Ok(())
        })
        .unwrap();
        db
    }

    #[test]
    fn archived_threads_never_start_queued_runs() {
        let db = db();
        db.with(|c| {
            let id = queue(c, "x")?;
            c.execute("UPDATE agents_threads SET archived = 1 WHERE id = 't1'", [])?;
            assert_eq!(next_queued(c, false)?, None);
            c.execute("UPDATE agents_threads SET archived = 0 WHERE id = 't1'", [])?;
            assert_eq!(next_queued(c, false)?, Some(id));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn a_clear_starts_the_next_run_on_a_new_session() {
        use crate::modules::agents::lifecycle::{clear_session_sync, transition_sync};
        use crate::modules::agents::state::RunState;
        let db = db();
        db.with(|c| {
            let first = queue(c, "x")?;
            for s in [RunState::Starting, RunState::Working, RunState::Done] {
                transition_sync(c, first, s, None)?;
            }
            insert_event(c, first, 0, "system", Some("init"), "{}")?;
            assert!(session_started(c, "t1")?);

            clear_session_sync(c, "t1")?;
            assert!(get_thread(c, "t1")?.new_session_next, "with nothing queued the thread keeps the clear");
            assert!(session_started(c, "t1")?, "the old session still counts until a run takes the clear");
            let second = queue(c, "y")?;
            assert!(get_run(c, second)?.new_session);
            assert!(!get_thread(c, "t1")?.new_session_next);
            assert!(!session_started(c, "t1")?);
            let old = get_thread(c, "t1")?.session_id;
            assert!(begin_new_session(c, second)?);
            assert_ne!(get_thread(c, "t1")?.session_id, old);
            insert_event(c, second, 0, "system", Some("init"), "{}")?;
            assert!(session_started(c, "t1")?);
            assert!(!begin_new_session(c, second)?, "a relaunch resumes the new session");
            assert!(!begin_new_session(c, first)?);

            let third = queue(c, "z")?;
            assert!(!get_run(c, third)?.new_session);
            clear_session_sync(c, "t1")?;
            assert!(get_run(c, third)?.new_session, "a queued run that never started takes the clear itself");
            assert!(!get_thread(c, "t1")?.new_session_next);
            assert!(matches!(clear_session_sync(c, "nope"), Err(AppError::NotFound(_))));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn next_queued_respects_usage_hold() {
        let db = db();
        db.with(|c| {
            let a = queue(c, "x")?;
            let b = queue(c, "y")?;
            assert_eq!(next_queued(c, false)?, Some(a));
            assert_eq!(next_queued(c, true)?, None);
            c.execute("UPDATE agents_runs SET usage_override = 1 WHERE id = ?1", [b])?;
            assert_eq!(next_queued(c, true)?, Some(b));
            assert_eq!(next_seq(c, a)?, 0);
            insert_event(c, a, 0, "system", Some("init"), "{}")?;
            assert_eq!(next_seq(c, a)?, 1);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn only_queued_and_paused_runs_wait() {
        let db = db();
        db.with(|c| {
            assert!(!any_waiting(c)?);
            let id = queue(c, "x")?;
            assert!(any_waiting(c)?);
            c.execute("UPDATE agents_runs SET state = 'working' WHERE id = ?1", [id])?;
            assert!(!any_waiting(c)?);
            c.execute("UPDATE agents_runs SET state = 'paused_limit' WHERE id = ?1", [id])?;
            assert!(any_waiting(c)?);
            c.execute("UPDATE agents_runs SET state = 'done' WHERE id = ?1", [id])?;
            assert!(!any_waiting(c)?);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn results_accumulate_across_pauses() {
        let db = db();
        db.with(|c| {
            let id = queue(c, "x")?;
            let r = ResultInfo {
                subtype: "success".into(),
                total_cost_usd: Some(0.5),
                num_turns: Some(2),
                duration_ms: Some(60_000),
                cache_read_tokens: Some(1_000),
                ..Default::default()
            };
            record_result(c, id, &r, Some(0))?;
            record_result(c, id, &r, Some(0))?;
            let run = get_run(c, id)?;
            assert_eq!((run.cost_usd, run.num_turns), (Some(1.0), Some(4)));
            let usage: (Option<i64>, Option<i64>, Option<i64>) = c.query_row(
                "SELECT duration_ms, cache_read_tokens, cache_creation_tokens FROM agents_runs WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            assert_eq!(usage, (Some(120_000), Some(2_000), None));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn summary_round_trip() {
        let db = db();
        db.with(|c| {
            let id = queue(c, "x")?;
            let s = Summary { run_id: id, files_changed: 1, insertions: 2, deletions: 3, ..Default::default() };
            save_summary(c, &s)?;
            assert_eq!(load_summary(c, id)?.unwrap().deletions, 3);
            assert_eq!(load_summary(c, id)?.unwrap().blocked, 0);
            insert_event(c, id, 0, "guard", Some("blocked"), "{}")?;
            insert_event(c, id, 1, "guard", Some("unguarded"), "{}")?;
            insert_event(c, id, 2, "guard", Some("blocked"), "{}")?;
            assert_eq!(load_summary(c, id)?.unwrap().blocked, 2);
            assert!(load_summary(c, 999)?.is_none());
            Ok(())
        })
        .unwrap();
    }
}
