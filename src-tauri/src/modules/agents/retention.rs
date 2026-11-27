//! Transcript retention (owner decision: 30 days). Once a run has been
//! finished for 30 days its raw stream lines are deleted; its transcript
//! items stay, and so do the rows other code still reads: `system/init`
//! (`store::session_started` decides `--resume` from it) and `guard` rows
//! (`store::blocked_count`). A run without items is never pruned.

use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::Connection;

use crate::core::db::Db;
use crate::core::error::AppResult;
use crate::core::jobs;

use super::state::TERMINAL_SQL;

pub const KEEP_DAYS: i64 = 30;
const JOB: &str = "agents.transcript_retention";
/// Soon after launch: the app is rarely open a whole day.
const FIRST: Duration = Duration::from_secs(5 * 60);
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// Rows that stay when a run's transcript is pruned.
const KEPT_ROWS: &str = "kind = 'guard' OR (kind = 'system' AND COALESCE(subtype, '') = 'init')";

/// Runs that ended before this instant are pruned (same format as `ended_at`).
pub fn cutoff(now: DateTime<Utc>) -> String {
    (now - chrono::Duration::days(KEEP_DAYS)).to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Finished runs that ended before `cutoff`, have items and still have prunable lines.
pub fn prunable_runs(c: &Connection, cutoff: &str) -> AppResult<Vec<i64>> {
    let mut st = c.prepare(&format!(
        "SELECT r.id FROM agents_runs r
         WHERE r.state IN ({TERMINAL_SQL}) AND r.ended_at IS NOT NULL AND r.ended_at < ?1
           AND EXISTS(SELECT 1 FROM agents_items i WHERE i.run_id = r.id)
           AND EXISTS(SELECT 1 FROM agents_events e WHERE e.run_id = r.id AND NOT ({KEPT_ROWS}))
         ORDER BY r.id"
    ))?;
    let v = st.query_map([cutoff], |r| r.get(0))?.collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

/// Delete one run's raw lines except the kept rows; returns rows deleted.
pub fn prune_run(c: &Connection, run_id: i64) -> AppResult<usize> {
    Ok(c.execute(&format!("DELETE FROM agents_events WHERE run_id = ?1 AND NOT ({KEPT_ROWS})"), [run_id])?)
}

/// Prune every eligible run, one run per lock so live runs keep writing.
pub async fn prune(db: &Db, now: DateTime<Utc>) -> AppResult<usize> {
    let cut = cutoff(now);
    let runs = db.call(move |c| prunable_runs(c, &cut)).await?;
    let mut deleted = 0;
    for run_id in runs {
        deleted += db.call(move |c| prune_run(c, run_id)).await?;
    }
    if deleted > 0 {
        log::info!("agents: pruned {deleted} transcript line(s) older than {KEEP_DAYS} days");
    }
    let today = now.date_naive();
    if let Err(e) = db.call(move |c| super::transcript_vacuum::after_prune(c, deleted, today)).await {
        log::warn!("agents: vacuuming after the transcript prune failed: {e}");
    }
    Ok(deleted)
}

/// Daily, on the clock (no network needed).
pub fn start(db: Db) {
    let schedule = jobs::Every { first: FIRST, every: EVERY, needs_network: false };
    jobs::spawn(JOB, schedule, move || {
        let db = db.clone();
        async move { prune(&db, Utc::now()).await }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::agents::items::fold_raw;
    use crate::modules::agents::items_store;
    use crate::modules::agents::store::insert_event;
    use crate::modules::agents::testkit::STREAM_RUN;

    fn stored_run(c: &mut Connection, state: &str, ended_at: Option<&str>) -> i64 {
        let id = crate::modules::agents::lifecycle::queue_run(c, "t1", "x").unwrap().run_id;
        c.execute("UPDATE agents_runs SET state = ?2, ended_at = ?3 WHERE id = ?1", rusqlite::params![id, state, ended_at]).unwrap();
        for (seq, (k, st, raw)) in STREAM_RUN.iter().enumerate() {
            items_store::record_line(c, id, seq as i64, k, *st, raw, &fold_raw(seq as i64, k, *st, raw)).unwrap();
        }
        id
    }

    fn kinds(c: &Connection, run_id: i64) -> Vec<String> {
        let mut st = c.prepare("SELECT kind || COALESCE('/' || subtype, '') FROM agents_events WHERE run_id = ?1 ORDER BY seq").unwrap();
        let v = st.query_map([run_id], |r| r.get(0)).unwrap().collect::<Result<Vec<_>, _>>().unwrap();
        v
    }

    #[test]
    fn cutoff_is_thirty_days_back_in_the_ended_at_format() {
        let now = DateTime::parse_from_rfc3339("2026-11-27T12:00:00Z").unwrap().with_timezone(&Utc);
        assert_eq!(cutoff(now), "2026-10-28T12:00:00.000Z");
    }

    #[test]
    fn old_finished_runs_keep_items_init_and_guard_rows() {
        let mut c = crate::modules::test_conn();
        crate::modules::agents::testkit::repo_and_thread(&c).unwrap();
        let old = stored_run(&mut c, "done", Some("2026-09-01T10:00:00.000Z"));
        let recent = stored_run(&mut c, "failed", Some("2026-11-20T10:00:00.000Z"));
        let paused = stored_run(&mut c, "paused_limit", None);
        let items_before = items_store::page(&c, old, None, 100).unwrap().items;
        let cut = "2026-10-28T12:00:00.000Z";

        assert_eq!(prunable_runs(&c, cut).unwrap(), vec![old]);
        let deleted = prune_run(&c, old).unwrap();
        assert_eq!(deleted, STREAM_RUN.len() - 2);
        assert_eq!(kinds(&c, old), ["system/init", "guard/blocked"]);
        assert_eq!(items_store::page(&c, old, None, 100).unwrap().items, items_before, "items are kept");
        assert!(items_store::result(&c, old, "toolu_read").unwrap().starts_with("1\timport"));
        assert!(crate::modules::agents::store::session_started(&c, "t1").unwrap());
        assert_eq!(crate::modules::agents::store::blocked_count(&c, old).unwrap(), 1);
        assert_eq!(kinds(&c, recent).len(), STREAM_RUN.len());
        assert_eq!(kinds(&c, paused).len(), STREAM_RUN.len());
        assert!(prunable_runs(&c, cut).unwrap().is_empty(), "nothing left to prune");
    }

    #[test]
    fn runs_without_items_are_never_pruned() {
        let c = crate::modules::test_conn();
        crate::modules::agents::testkit::repo_and_thread(&c).unwrap();
        let id = crate::modules::agents::lifecycle::queue_run(&c, "t1", "x").unwrap().run_id;
        c.execute("UPDATE agents_runs SET state = 'done', ended_at = '2026-01-01T00:00:00.000Z' WHERE id = ?1", [id]).unwrap();
        insert_event(&c, id, 0, "assistant", None, r#"{"type":"assistant","message":{"content":[]}}"#).unwrap();
        insert_event(&c, id, 1, "system", None, r#"{"type":"system"}"#).unwrap();
        assert!(prunable_runs(&c, "2026-10-28T12:00:00.000Z").unwrap().is_empty());
    }

    #[tokio::test]
    async fn the_job_prunes_through_the_shared_connection() {
        let db = crate::modules::test_db();
        let old = db
            .with(|c| {
                crate::modules::agents::testkit::repo_and_thread(c)?;
                Ok(stored_run(c, "cancelled", Some("2026-01-01T00:00:00.000Z")))
            })
            .unwrap();
        let now = DateTime::parse_from_rfc3339("2026-11-27T12:00:00Z").unwrap().with_timezone(&Utc);
        assert_eq!(prune(&db, now).await.unwrap(), STREAM_RUN.len() - 2);
        let last_vacuum = || db.with(|c| Ok(crate::core::settings::get::<String>(c, crate::modules::agents::transcript_vacuum::LAST_KEY))).unwrap();
        assert_eq!(last_vacuum().as_deref(), Some("2026-11-27"), "a prune that deleted rows vacuums");
        assert_eq!(prune(&db, now).await.unwrap(), 0);
        assert_eq!(db.with(|c| Ok(kinds(c, old))).unwrap(), ["system/init", "guard/blocked"]);
    }
}
