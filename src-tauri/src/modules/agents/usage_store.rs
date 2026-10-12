//! Usage guard, database half: the latest known limit state (one row in
//! `agents_usage`), the guard settings, and paused-run bookkeeping.

use chrono::{TimeZone, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::core::error::AppResult;
use crate::core::time::now_rfc3339;

use super::lifecycle::PauseReason;
use super::state::RunState;
use super::usage::{self, Level, LimitInfo};

pub const THRESHOLD_KEY: &str = "agents.usageThresholdPct";
pub const AUTO_RESUME_KEY: &str = "agents.autoResume";

pub fn now_epoch() -> i64 {
    Utc::now().timestamp()
}

pub fn epoch_to_rfc3339(secs: i64) -> Option<String> {
    Utc.timestamp_opt(secs, 0).single().map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

pub fn threshold(c: &Connection) -> f64 {
    usage::clamp_threshold(crate::core::settings::value(c, THRESHOLD_KEY).and_then(|v| v.as_f64()))
}

pub fn auto_resume(c: &Connection) -> bool {
    crate::core::settings::value(c, AUTO_RESUME_KEY).and_then(|v| v.as_bool()).unwrap_or(true)
}

/// Persist what the CLI just reported. `source` is "event", "assistant" or "result".
pub fn save(c: &Connection, info: &LimitInfo, source: &str) -> AppResult<()> {
    c.execute(
        "INSERT INTO agents_usage(id, status, limit_type, utilization, resets_at, overage_status, source, observed_at)
         VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(id) DO UPDATE SET status = excluded.status, limit_type = excluded.limit_type,
           utilization = excluded.utilization, resets_at = excluded.resets_at,
           overage_status = excluded.overage_status, source = excluded.source, observed_at = excluded.observed_at",
        params![info.status, info.limit_type, info.utilization, info.resets_at, info.overage_status, source, now_rfc3339()],
    )?;
    Ok(())
}

/// Latest known state and when it was observed.
pub fn load(c: &Connection) -> AppResult<Option<(LimitInfo, String)>> {
    Ok(c
        .query_row(
            "SELECT status, limit_type, utilization, resets_at, overage_status, observed_at FROM agents_usage WHERE id = 1",
            [],
            |r| {
                Ok((
                    LimitInfo {
                        status: r.get(0)?,
                        limit_type: r.get(1)?,
                        utilization: r.get(2)?,
                        resets_at: r.get(3)?,
                        overage_status: r.get(4)?,
                    },
                    r.get(5)?,
                ))
            },
        )
        .optional()?)
}

/// Whether queued runs should wait right now.
pub fn hold_now(c: &Connection, now: i64) -> AppResult<bool> {
    let info = load(c)?.map(|(i, _)| i);
    Ok(usage::should_hold(info.as_ref(), threshold(c), now))
}

/// Paused runs whose resume time has come. Usage pauses wait for auto-resume;
/// runs interrupted by a restart always resume (the owner never chose to stop them).
pub fn due_paused(c: &Connection, now: i64) -> AppResult<Vec<i64>> {
    let mut st = c.prepare(
        "SELECT id, resume_at FROM agents_runs WHERE state = ?2 AND resume_at IS NOT NULL
           AND (?1 = 1 OR pause_reason = ?3) ORDER BY resume_at, id",
    )?;
    let rows = st
        .query_map(params![auto_resume(c) as i64, RunState::PausedLimit.as_str(), PauseReason::Restart.as_str()], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows.into_iter().filter(|(_, at)| usage::resume_due(*at, true, now)).map(|(id, _)| id).collect())
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UsageView {
    pub known: bool,
    pub status: Option<String>,
    pub limit_type: Option<String>,
    /// 0–100 when the CLI reported utilization.
    pub percent: Option<f64>,
    pub resets_at: Option<String>,
    pub level: Level,
    pub held: bool,
    pub threshold_pct: f64,
    pub auto_resume: bool,
    pub observed_at: Option<String>,
}

pub fn view(c: &Connection, now: i64) -> AppResult<UsageView> {
    let threshold = threshold(c);
    let auto = auto_resume(c);
    let Some((info, observed)) = load(c)? else {
        return Ok(UsageView {
            known: false, status: None, limit_type: None, percent: None, resets_at: None, level: Level::Ok,
            held: false, threshold_pct: threshold, auto_resume: auto, observed_at: None,
        });
    };
    let stale = usage::is_stale(&info, now);
    Ok(UsageView {
        known: !stale,
        status: Some(info.status.clone()),
        limit_type: info.limit_type.clone(),
        percent: if stale { None } else { usage::percent(&info) },
        resets_at: info.resets_at.and_then(epoch_to_rfc3339),
        level: usage::level(&info, threshold, now),
        held: usage::should_hold(Some(&info), threshold, now),
        threshold_pct: threshold,
        auto_resume: auto,
        observed_at: Some(observed),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::Db;
    use crate::modules::agents::lifecycle::{self, Pause};
    use crate::modules::agents::store;

    fn db() -> Db {
        let db = crate::modules::test_db();
        db.with(|c| {
            c.execute("INSERT INTO agents_repos(name, path) VALUES ('r', '/tmp/r')", [])?;
            crate::modules::agents::testkit::Thread { model: "auto", ..Default::default() }.insert(c)?;
            Ok(())
        })
        .unwrap();
        db
    }

    #[test]
    fn state_round_trip_and_hold() {
        db().with(|c| {
            assert!(load(c)?.is_none());
            assert!(!hold_now(c, 0)?);
            let info = LimitInfo { status: "allowed_warning".into(), utilization: Some(0.9), resets_at: Some(1_000), ..Default::default() };
            save(c, &info, "event")?;
            assert_eq!(load(c)?.map(|(i, _)| i), Some(info.clone()));
            assert!(hold_now(c, 10)?);
            crate::core::settings::put(c, THRESHOLD_KEY, &serde_json::json!(95))?;
            assert!(!hold_now(c, 10)?);
            let v = view(c, 10)?;
            assert_eq!((v.known, v.level, v.percent.map(f64::round)), (true, Level::Warning, Some(90.0)));
            assert!(!view(c, 2_000)?.known, "a reset window is stale");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn paused_runs_come_due() {
        db().with(|c| {
            let id = lifecycle::queue_run(c, "t1", "x")?.run_id;
            lifecycle::transition_sync(c, id, RunState::Starting, None)?;
            lifecycle::transition_sync(c, id, RunState::Working, None)?;
            lifecycle::pause_sync(c, id, &Pause { reason: PauseReason::Usage, resume_at: 500, note: "paused" })?;
            assert!(due_paused(c, 499)?.is_empty());
            assert_eq!(due_paused(c, 500)?, vec![id]);
            crate::core::settings::put(c, AUTO_RESUME_KEY, &serde_json::json!(false))?;
            assert!(due_paused(c, 900)?.is_empty());
            let run = store::get_run(c, id)?;
            assert_eq!((run.pauses, run.resume_at), (1, Some(500)));
            c.execute("UPDATE agents_runs SET pause_reason = 'restart' WHERE id = ?1", [id])?;
            assert_eq!(due_paused(c, 900)?, vec![id], "a run interrupted by a restart resumes even with auto-resume off");
            Ok(())
        })
        .unwrap();
    }
}
