//! Agent usage per repository, database half and the `agents_usage_by_repo`
//! command. The roll-up itself is pure (`usage_report`); this file reads the
//! runs that may fall in a window and turns local days into UTC bounds.

use chrono::NaiveDate;
use rusqlite::{params, Connection};
use serde::Serialize;
use tauri::State;

use crate::core::error::{AppError, AppResult};
use crate::core::time::parse_day;
use crate::core::AppState;
use crate::core::time::local_midnight_utc;

use super::usage_report::{self, Bounds, DayWindow, RepoUsage, RunRow, Totals};

/// A superset of the runs that count or started in `[?1, ?2)`; the pure
/// roll-up applies the exact rule. NULL bounds are open.
const RUN_ROWS: &str = "
    SELECT t.repo_id, r.name, t.id, t.title, ru.state, ru.started_at, ru.ended_at, ru.created_at,
           ru.duration_ms, ru.num_turns, ru.input_tokens, ru.output_tokens,
           ru.cache_read_tokens, ru.cache_creation_tokens, ru.cost_usd
    FROM agents_runs ru
    JOIN agents_threads t ON t.id = ru.thread_id
    JOIN agents_repos r ON r.id = t.repo_id
    WHERE (?1 IS NULL OR COALESCE(ru.ended_at, ru.started_at, ru.created_at) >= ?1 OR ru.started_at >= ?1)
      AND (?2 IS NULL OR COALESCE(ru.ended_at, ru.started_at, ru.created_at) < ?2 OR ru.started_at < ?2)";

pub fn load_rows(c: &Connection, bounds: &Bounds) -> AppResult<Vec<RunRow>> {
    let mut st = c.prepare_cached(RUN_ROWS)?;
    let rows = st
        .query_map(params![bounds.from, bounds.to], |r| {
            Ok(RunRow {
                repo_id: r.get(0)?,
                repo: r.get(1)?,
                thread_id: r.get(2)?,
                thread_title: r.get(3)?,
                state: r.get(4)?,
                started_at: r.get(5)?,
                ended_at: r.get(6)?,
                created_at: r.get(7)?,
                duration_ms: r.get(8)?,
                num_turns: r.get(9)?,
                input_tokens: r.get(10)?,
                output_tokens: r.get(11)?,
                cache_read_tokens: r.get(12)?,
                cache_creation_tokens: r.get(13)?,
                cost_usd: r.get(14)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Per-repo usage for instant bounds (the Weekly Review passes its own).
pub fn by_repo(c: &Connection, bounds: &Bounds) -> AppResult<Vec<RepoUsage>> {
    Ok(usage_report::aggregate(&load_rows(c, bounds)?, bounds))
}

/// Local-midnight UTC bounds for a day window; `None` is unbounded.
pub fn bounds_of(w: Option<DayWindow>) -> Bounds {
    match w {
        Some(w) => Bounds::between(local_midnight_utc(w.from), local_midnight_utc(w.to)),
        None => Bounds::default(),
    }
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UsageReport {
    pub range: String,
    /// First and last local day of the window (`YYYY-MM-DD`); `None` for "all".
    pub from: Option<String>,
    pub to: Option<String>,
    pub repos: Vec<RepoUsage>,
    pub totals: Totals,
    /// The window before, for the change line; `None` for "all".
    pub previous: Option<Totals>,
}

fn day(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub fn report(c: &Connection, range: &str, week_start: Option<NaiveDate>, today: NaiveDate) -> AppResult<UsageReport> {
    let w = usage_report::windows(range, week_start, today)
        .ok_or_else(|| AppError::invalid(format!("range must be one of {}", usage_report::RANGES.join(", "))))?;
    let current = by_repo(c, &bounds_of(w.current))?;
    let (repos, previous) = match w.previous {
        Some(p) => {
            let prev = by_repo(c, &bounds_of(Some(p)))?;
            let prev_total = usage_report::total(&prev);
            (usage_report::with_previous(current, &prev), Some(prev_total))
        }
        None => (current, None),
    };
    Ok(UsageReport {
        range: range.to_string(),
        from: w.current.map(|x| day(x.from)),
        to: w.current.map(|x| day(x.last())),
        totals: usage_report::total(&repos),
        repos,
        previous,
    })
}

/// How much each repository used the agents: `range` is "week" (the
/// Monday–Sunday week holding `week_start`, default this week), "month" (the
/// 30 days ending `today`) or "all". `today` is the frontend's local day.
#[tauri::command]
#[specta::specta]
pub async fn agents_usage_by_repo(
    state: State<'_, AppState>,
    range: String,
    week_start: Option<String>,
    today: Option<String>,
) -> AppResult<UsageReport> {
    if !usage_report::RANGES.contains(&range.as_str()) {
        return Err(AppError::invalid(format!("range must be one of {}", usage_report::RANGES.join(", "))));
    }
    let week_start = week_start.as_deref().map(parse_day).transpose()?;
    let today = match today.as_deref() {
        Some(t) => parse_day(t)?,
        None => chrono::Local::now().date_naive(),
    };
    state.db.call(move |c| report(c, &range, week_start, today)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::Db;
    

    fn db() -> Db {
        let db = crate::modules::test_db();
        db.with(|c| {
            c.execute("INSERT INTO agents_repos(id, name, path) VALUES (1, 'dossier', '/d'), (2, 'habits', '/p')", [])?;
            let thread = "INSERT INTO agents_threads(id, repo_id, title, branch, worktree_path, base_ref, session_id, model, permission_mode)
                          VALUES (?1, ?2, ?3, 'b', '/w', 'main', 's', 'auto', 'acceptEdits')";
            c.execute(thread, params!["t1", 1, "Usage page"])?;
            c.execute(thread, params!["t2", 2, "Charts"])?;
            let run = "INSERT INTO agents_runs(thread_id, prompt, state, started_at, ended_at, duration_ms, output_tokens, cost_usd)
                       VALUES (?1, 'p', ?2, ?3, ?4, ?5, ?6, ?7)";
            // Mid-day UTC, so these days hold in any local time zone.
            c.execute(run, params!["t1", "done", "2026-10-07T12:00:00.000Z", "2026-10-07T13:00:00.000Z", 3_000_000, 500, 1.25])?;
            c.execute(run, params!["t1", "failed", "2026-09-30T12:00:00.000Z", "2026-09-30T12:20:00.000Z", None::<i64>, 100, None::<f64>])?;
            c.execute(run, params!["t2", "done", "2026-08-01T12:00:00.000Z", "2026-08-01T12:10:00.000Z", 600_000, 50, None::<f64>])?;
            Ok(())
        })
        .unwrap();
        db
    }

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn week_report_compares_with_last_week() {
        db().with(|c| {
            let r = report(c, "week", None, d("2026-10-08"))?;
            assert_eq!((r.from.as_deref(), r.to.as_deref()), (Some("2026-10-05"), Some("2026-10-11")));
            assert_eq!(r.repos.len(), 1);
            let repo = &r.repos[0];
            assert_eq!((repo.repo.as_str(), repo.usage.run_time_ms, repo.usage.tokens), ("dossier", 3_000_000, 500));
            assert_eq!((repo.prev_run_time_ms, repo.prev_tokens), (Some(20 * 60_000), Some(100)));
            assert_eq!(r.totals.cost_usd, Some(1.25));
            assert_eq!(r.previous.as_ref().map(|p| p.failed), Some(1));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn all_time_has_every_repo_and_no_previous() {
        db().with(|c| {
            let r = report(c, "all", None, d("2026-10-08"))?;
            assert!(r.previous.is_none() && r.from.is_none());
            assert_eq!(r.repos.iter().map(|x| x.repo.as_str()).collect::<Vec<_>>(), ["dossier", "habits"]);
            assert_eq!(r.totals.runs, 3);
            assert!(report(c, "decade", None, d("2026-10-08")).is_err());
            Ok(())
        })
        .unwrap();
    }
}
