//! Agent usage per repository, pure half: which window a range covers, how
//! one run's time is measured, and the per-repo roll-up (runs, outcomes, run
//! time, turns, tokens, API-equivalent cost, busiest threads).
//!
//! A run counts toward the window it ended in (or started in, or was queued
//! in, while it has not ended), the same rule the Weekly Review uses; "runs
//! started" counts the runs whose start fell inside the window. Cost is the
//! CLI's `total_cost_usd`, an API-list-price estimate even when the owner runs
//! on a subscription, so the UI leads with time and tokens.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, NaiveDate};
use serde::Serialize;

/// Accepted `range` values for `agents_usage_by_repo`.
pub const RANGES: &[&str] = &["week", "month", "all"];
/// The rolling "30 days" range, today included.
pub const MONTH_DAYS: i64 = 30;
/// Threads listed per repository.
pub const BUSIEST_PER_REPO: usize = 3;

/// Local calendar days `[from, to)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayWindow {
    pub from: NaiveDate,
    pub to: NaiveDate,
}

impl DayWindow {
    /// The last day inside the window.
    pub fn last(&self) -> NaiveDate {
        self.to - Duration::days(1)
    }
}

/// The window a range covers and the one before it (for "vs last week").
/// Both are `None` for "all".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Windows {
    pub current: Option<DayWindow>,
    pub previous: Option<DayWindow>,
}

/// `week`: the Monday–Sunday week holding `week_start` (or today);
/// `month`: the 30 days ending today; `all`: everything. `None` for anything else.
pub fn windows(range: &str, week_start: Option<NaiveDate>, today: NaiveDate) -> Option<Windows> {
    match range {
        "week" => {
            let monday = crate::core::day::monday_of(week_start.unwrap_or(today));
            Some(Windows {
                current: Some(DayWindow { from: monday, to: monday + Duration::days(7) }),
                previous: Some(DayWindow { from: monday - Duration::days(7), to: monday }),
            })
        }
        "month" => {
            let to = today + Duration::days(1);
            let from = to - Duration::days(MONTH_DAYS);
            Some(Windows {
                current: Some(DayWindow { from, to }),
                previous: Some(DayWindow { from: from - Duration::days(MONTH_DAYS), to: from }),
            })
        }
        "all" => Some(Windows { current: None, previous: None }),
        _ => None,
    }
}

/// Instant bounds `[from, to)` as RFC 3339 UTC text; `None` is unbounded.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bounds {
    pub from: Option<String>,
    pub to: Option<String>,
}

impl Bounds {
    pub fn between(from: impl Into<String>, to: impl Into<String>) -> Self {
        Self { from: Some(from.into()), to: Some(to.into()) }
    }

    pub fn holds(&self, at: &str) -> bool {
        self.from.as_deref().map_or(true, |f| at >= f) && self.to.as_deref().map_or(true, |t| at < t)
    }
}

/// One run with its repository and thread, as read from the database.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RunRow {
    pub repo_id: i64,
    pub repo: String,
    pub thread_id: String,
    pub thread_title: String,
    pub state: String,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub created_at: String,
    pub duration_ms: Option<i64>,
    pub num_turns: Option<i64>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub cache_read_tokens: Option<i64>,
    pub cache_creation_tokens: Option<i64>,
    pub cost_usd: Option<f64>,
}

impl RunRow {
    /// The instant that places the run in a window.
    pub fn anchor(&self) -> &str {
        self.ended_at.as_deref().or(self.started_at.as_deref()).unwrap_or(&self.created_at)
    }
}

/// How long a run worked: the CLI's `duration_ms` when recorded, else the
/// span from start to end (older runs). `None` while a run has not ended.
pub fn run_time_ms(duration_ms: Option<i64>, started_at: Option<&str>, ended_at: Option<&str>) -> Option<i64> {
    if let Some(d) = duration_ms.filter(|d| *d >= 0) {
        return Some(d);
    }
    let start = DateTime::parse_from_rfc3339(started_at?).ok()?;
    let end = DateTime::parse_from_rfc3339(ended_at?).ok()?;
    let ms = (end - start).num_milliseconds();
    (ms >= 0).then_some(ms)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    /// Runs counted in the window (by the anchor rule above).
    pub runs: i64,
    /// Runs whose start fell inside the window.
    pub runs_started: i64,
    pub finished: i64,
    pub failed: i64,
    /// Runs the owner stopped (state `cancelled`).
    pub stopped: i64,
    pub run_time_ms: i64,
    /// Runs whose time is known; the rest have not ended.
    pub timed_runs: i64,
    pub turns: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_creation_tokens: i64,
    /// Input + cache writes + output: the tokens the model processed fresh.
    /// Cache reads are reported apart because they dwarf everything else.
    pub tokens: i64,
    /// API-equivalent estimate; `None` when no run recorded one.
    pub cost_usd: Option<f64>,
}

impl Totals {
    fn add_run(&mut self, r: &RunRow) {
        self.runs += 1;
        match r.state.as_str() {
            "done" => self.finished += 1,
            "failed" => self.failed += 1,
            "cancelled" => self.stopped += 1,
            _ => {}
        }
        if let Some(ms) = run_time_ms(r.duration_ms, r.started_at.as_deref(), r.ended_at.as_deref()) {
            self.run_time_ms += ms;
            self.timed_runs += 1;
        }
        self.turns += r.num_turns.unwrap_or(0);
        self.input_tokens += r.input_tokens.unwrap_or(0);
        self.output_tokens += r.output_tokens.unwrap_or(0);
        self.cache_read_tokens += r.cache_read_tokens.unwrap_or(0);
        self.cache_creation_tokens += r.cache_creation_tokens.unwrap_or(0);
        self.tokens = self.input_tokens + self.cache_creation_tokens + self.output_tokens;
        if let Some(c) = r.cost_usd {
            self.cost_usd = Some(self.cost_usd.unwrap_or(0.0) + c);
        }
    }

    fn merge(&mut self, o: &Totals) {
        self.runs += o.runs;
        self.runs_started += o.runs_started;
        self.finished += o.finished;
        self.failed += o.failed;
        self.stopped += o.stopped;
        self.run_time_ms += o.run_time_ms;
        self.timed_runs += o.timed_runs;
        self.turns += o.turns;
        self.input_tokens += o.input_tokens;
        self.output_tokens += o.output_tokens;
        self.cache_read_tokens += o.cache_read_tokens;
        self.cache_creation_tokens += o.cache_creation_tokens;
        self.tokens += o.tokens;
        self.cost_usd = match (self.cost_usd, o.cost_usd) {
            (None, None) => None,
            (a, b) => Some(a.unwrap_or(0.0) + b.unwrap_or(0.0)),
        };
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ThreadUsage {
    pub thread_id: String,
    pub title: String,
    pub runs: i64,
    pub run_time_ms: i64,
    pub tokens: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RepoUsage {
    pub repo_id: i64,
    pub repo: String,
    pub usage: Totals,
    /// The previous window's run time and tokens; `None` when the range has none.
    pub prev_run_time_ms: Option<i64>,
    pub prev_tokens: Option<i64>,
    /// Up to three threads, most run time first.
    pub busiest: Vec<ThreadUsage>,
}

/// Roll runs up per repository for `bounds`. Busiest repos first.
pub fn aggregate(rows: &[RunRow], bounds: &Bounds) -> Vec<RepoUsage> {
    let mut repos: BTreeMap<i64, (RepoUsage, BTreeMap<String, ThreadUsage>)> = BTreeMap::new();
    for r in rows {
        let counted = bounds.holds(r.anchor());
        let started = r.started_at.as_deref().is_some_and(|s| bounds.holds(s));
        if !counted && !started {
            continue;
        }
        let (repo, threads) = repos.entry(r.repo_id).or_insert_with(|| {
            (RepoUsage { repo_id: r.repo_id, repo: r.repo.clone(), ..Default::default() }, BTreeMap::new())
        });
        if started {
            repo.usage.runs_started += 1;
        }
        if counted {
            let before = (repo.usage.run_time_ms, repo.usage.tokens);
            repo.usage.add_run(r);
            let t = threads.entry(r.thread_id.clone()).or_insert_with(|| ThreadUsage {
                thread_id: r.thread_id.clone(),
                title: r.thread_title.clone(),
                ..Default::default()
            });
            t.runs += 1;
            t.run_time_ms += repo.usage.run_time_ms - before.0;
            t.tokens += repo.usage.tokens - before.1;
        }
    }
    let mut out: Vec<RepoUsage> = repos
        .into_values()
        .map(|(repo, threads)| RepoUsage { busiest: busiest(threads.into_values().collect()), ..repo })
        .collect();
    out.sort_by(|a, b| {
        b.usage
            .run_time_ms
            .cmp(&a.usage.run_time_ms)
            .then(b.usage.tokens.cmp(&a.usage.tokens))
            .then(b.usage.runs.cmp(&a.usage.runs))
            .then(a.repo.cmp(&b.repo))
    });
    out
}

fn busiest(mut threads: Vec<ThreadUsage>) -> Vec<ThreadUsage> {
    threads.sort_by(|a, b| {
        b.run_time_ms.cmp(&a.run_time_ms).then(b.tokens.cmp(&a.tokens)).then(b.runs.cmp(&a.runs)).then(a.title.cmp(&b.title))
    });
    threads.truncate(BUSIEST_PER_REPO);
    threads
}

/// Attach the previous window's time and tokens to each repo. A repo used
/// only last time keeps a zero row so its drop shows.
pub fn with_previous(current: Vec<RepoUsage>, previous: &[RepoUsage]) -> Vec<RepoUsage> {
    let prev_of = |id: i64| previous.iter().find(|p| p.repo_id == id);
    let mut out: Vec<RepoUsage> = current
        .into_iter()
        .map(|r| {
            let p = prev_of(r.repo_id);
            RepoUsage {
                prev_run_time_ms: Some(p.map_or(0, |p| p.usage.run_time_ms)),
                prev_tokens: Some(p.map_or(0, |p| p.usage.tokens)),
                ..r
            }
        })
        .collect();
    for p in previous {
        let used = p.usage.run_time_ms > 0 || p.usage.tokens > 0;
        if used && !out.iter().any(|r| r.repo_id == p.repo_id) {
            out.push(RepoUsage {
                repo_id: p.repo_id,
                repo: p.repo.clone(),
                prev_run_time_ms: Some(p.usage.run_time_ms),
                prev_tokens: Some(p.usage.tokens),
                ..Default::default()
            });
        }
    }
    out
}

pub fn total(repos: &[RepoUsage]) -> Totals {
    let mut t = Totals::default();
    for r in repos {
        t.merge(&r.usage);
    }
    t
}

#[cfg(test)]
#[path = "usage_report_tests.rs"]
mod tests;
