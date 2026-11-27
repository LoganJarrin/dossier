//! One-time upgrade of transcripts stored before `event_cap` and `items`:
//! builds each run's items from its full lines, then caps old tool output
//! and trims old init lines, one run per transaction. Runs from
//! `agents::setup` (migrations are SQL only), before any run starts, and is
//! marked done in settings so it runs once. The rewrite frees pages without
//! shrinking the file; `agents::setup` then runs `transcript_vacuum::after_upgrade`.

use rusqlite::{params, Connection};

use crate::core::db::Db;
use crate::core::error::AppResult;
use crate::core::settings;

use super::event_cap;
use super::items;
use super::items_store;

pub const DONE_KEY: &str = "agents.transcripts_upgraded_v1";

/// Rewrite every run once; returns the number of rows rewritten.
pub fn run_once(db: &Db) -> AppResult<usize> {
    if db.with(|c| Ok(settings::get::<bool>(c, DONE_KEY).unwrap_or(false)))? {
        return Ok(0);
    }
    let runs: Vec<i64> = db.with(|c| {
        let mut st = c.prepare("SELECT DISTINCT run_id FROM agents_events ORDER BY run_id")?;
        let v = st.query_map([], |r| r.get(0))?.collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    })?;
    let mut rewritten = 0;
    for run_id in runs {
        rewritten += db.with(|c| upgrade_run(c, run_id))?;
    }
    db.with(|c| settings::put(c, DONE_KEY, &true))?;
    Ok(rewritten)
}

/// Build one run's items from its stored lines (unless it already has items,
/// which may outlive pruned lines), then cap the lines, in a single transaction.
pub fn upgrade_run(c: &mut Connection, run_id: i64) -> AppResult<usize> {
    let tx = c.transaction()?;
    let rows: Vec<(i64, i64, String, Option<String>, String)> = {
        let mut st = tx.prepare("SELECT id, seq, kind, subtype, json FROM agents_events WHERE run_id = ?1 ORDER BY seq")?;
        let v = st
            .query_map([run_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        v
    };
    let has_items: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM agents_items WHERE run_id = ?1)", [run_id], |r| r.get(0))?;
    let mut n = 0;
    for (id, seq, kind, subtype, json) in rows {
        if !has_items {
            let changes = items::fold_raw(seq, &kind, subtype.as_deref(), &json);
            items_store::write(&tx, run_id, &changes)?;
        }
        if let std::borrow::Cow::Owned(capped) = event_cap::cap_line(&kind, subtype.as_deref(), &json) {
            tx.execute("UPDATE agents_events SET json = ?2 WHERE id = ?1", params![id, capped])?;
            n += 1;
        }
    }
    tx.commit()?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::agents::store::insert_event;

    #[test]
    fn old_rows_are_capped_once() {
        let db = crate::modules::test_db();
        let big_user = serde_json::json!({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "x".repeat(40_000)}]}}).to_string();
        let init = r#"{"type":"system","subtype":"init","session_id":"s","model":"m","tools":["Bash"]}"#;
        let small = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t2","content":"ok"}]}}"#;
        let run = db
            .with(|c| {
                crate::modules::agents::testkit::repo_and_thread(c)?;
                let run = crate::modules::agents::lifecycle::queue_run(c, "t1", "x")?.run_id;
                insert_event(c, run, 0, "system", Some("init"), init)?;
                insert_event(c, run, 1, "user", None, &big_user)?;
                insert_event(c, run, 2, "user", None, small)?;
                Ok(run)
            })
            .unwrap();
        assert_eq!(run_once(&db).unwrap(), 2);
        let rows: Vec<String> = db
            .with(|c| {
                let mut st = c.prepare("SELECT json FROM agents_events WHERE run_id = ?1 ORDER BY seq")?;
                let v = st.query_map([run], |r| r.get(0))?.collect::<Result<Vec<_>, _>>()?;
                Ok(v)
            })
            .unwrap();
        assert!(!rows[0].contains("tools") && rows[0].contains("\"session_id\":\"s\""));
        assert!(rows[1].len() <= event_cap::TEXT_CAP + 200 && rows[1].contains("bytes truncated"));
        assert_eq!(rows[2], small);
        assert!(db.with(|c| crate::modules::agents::store::session_started(c, "t1")).unwrap());
        assert_eq!(run_once(&db).unwrap(), 0, "marked done");
    }

    #[test]
    fn backfill_matches_the_live_path_and_keeps_full_result_sizes() {
        use crate::modules::agents::{items, items_store, testkit::STREAM_RUN};
        let db = crate::modules::test_db();
        let big = serde_json::json!({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_bash", "content": "y".repeat(30_000)}]}}).to_string();
        let (old, live) = db
            .with(|c| {
                crate::modules::agents::testkit::repo_and_thread(c)?;
                let old = crate::modules::agents::lifecycle::queue_run(c, "t1", "x")?.run_id;
                let live = crate::modules::agents::lifecycle::queue_run(c, "t1", "y")?.run_id;
                for (seq, (k, st, raw)) in STREAM_RUN.iter().enumerate() {
                    insert_event(c, old, seq as i64, k, *st, raw)?;
                    let capped = event_cap::cap_line(k, *st, raw);
                    items_store::record_line(c, live, seq as i64, k, *st, &capped, &items::fold_raw(seq as i64, k, *st, raw))?;
                }
                let next = STREAM_RUN.len() as i64;
                insert_event(c, old, next, "user", None, &big)?;
                items_store::record_line(c, live, next, "user", None, &event_cap::cap_line("user", None, &big), &items::fold_raw(next, "user", None, &big))?;
                c.execute("DELETE FROM agents_items WHERE run_id = ?1", [old])?;
                Ok((old, live))
            })
            .unwrap();
        run_once(&db).unwrap();
        let strip = |p: items_store::ItemsPage| p.items.into_iter().map(|i| (i.item_id, i.ordinal, i.kind, i.status, i.text, i.result_head, i.result_bytes, i.is_error)).collect::<Vec<_>>();
        let (a, b) = db.with(|c| Ok((items_store::page(c, old, None, 100)?, items_store::page(c, live, None, 100)?))).unwrap();
        let (a, b) = (strip(a), strip(b));
        assert_eq!(a, b);
        let bash = a.iter().find(|i| i.0 == "toolu_bash").unwrap();
        assert_eq!(bash.6, Some(30_000), "size from the full line, before capping");
        assert_eq!(db.with(|c| items_store::result(c, old, "toolu_bash")).unwrap(), db.with(|c| items_store::result(c, live, "toolu_bash")).unwrap());
    }

    #[test]
    fn a_rerun_after_pruning_keeps_existing_items() {
        use crate::modules::agents::{items_store, retention, testkit::STREAM_RUN};
        let db = crate::modules::test_db();
        let run = db
            .with(|c| {
                crate::modules::agents::testkit::repo_and_thread(c)?;
                let run = crate::modules::agents::lifecycle::queue_run(c, "t1", "x")?.run_id;
                c.execute("UPDATE agents_runs SET state = 'done', ended_at = '2026-01-01T00:00:00.000Z' WHERE id = ?1", [run])?;
                for (seq, (k, st, raw)) in STREAM_RUN.iter().enumerate() {
                    insert_event(c, run, seq as i64, k, *st, raw)?;
                }
                Ok(run)
            })
            .unwrap();
        run_once(&db).unwrap();
        let before = db.with(|c| items_store::page(c, run, None, 100)).unwrap().items;
        assert_eq!(before.len(), 10);
        db.with(|c| {
            retention::prune_run(c, run)?;
            c.execute("DELETE FROM settings WHERE key = ?1", [DONE_KEY])?;
            Ok(())
        })
        .unwrap();
        run_once(&db).unwrap();
        assert_eq!(db.with(|c| items_store::page(c, run, None, 100)).unwrap().items, before);
    }
}
