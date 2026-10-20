//! Tests for `usage_report`: windows, run time and the per-repo roll-up.

use super::*;

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn row(repo_id: i64, thread: &str, state: &str, ended: Option<&str>) -> RunRow {
    RunRow {
        repo_id,
        repo: if repo_id == 1 { "dossier".into() } else { "habits".into() },
        thread_id: thread.into(),
        thread_title: format!("Thread {thread}"),
        state: state.into(),
        started_at: ended.map(|_| "2026-10-07T10:00:00.000Z".into()),
        ended_at: ended.map(str::to_string),
        created_at: "2026-10-07T09:59:00.000Z".into(),
        ..Default::default()
    }
}

fn week() -> Bounds {
    Bounds::between("2026-10-05T04:00:00Z", "2026-10-12T04:00:00Z")
}

#[test]
fn week_window_runs_monday_to_sunday() {
    let w = windows("week", None, d("2026-10-07")).unwrap();
    assert_eq!(w.current, Some(DayWindow { from: d("2026-10-05"), to: d("2026-10-12") }));
    assert_eq!(w.previous, Some(DayWindow { from: d("2026-09-28"), to: d("2026-10-05") }));
    assert_eq!(w.current.unwrap().last(), d("2026-10-11"));
    let picked = windows("week", Some(d("2026-09-30")), d("2026-10-07")).unwrap();
    assert_eq!(picked.current.unwrap().from, d("2026-09-28"));
    assert_eq!(windows("week", None, d("2026-10-11")).unwrap().current.unwrap().from, d("2026-10-05"), "Sunday ends the week");
}

#[test]
fn month_window_is_thirty_days_ending_today() {
    let w = windows("month", None, d("2026-10-20")).unwrap();
    assert_eq!(w.current, Some(DayWindow { from: d("2026-09-21"), to: d("2026-10-21") }));
    assert_eq!(w.previous, Some(DayWindow { from: d("2026-08-22"), to: d("2026-09-21") }));
}

#[test]
fn all_and_unknown_ranges() {
    assert_eq!(windows("all", None, d("2026-10-20")), Some(Windows { current: None, previous: None }));
    assert_eq!(windows("year", None, d("2026-10-20")), None);
    assert!(Bounds::default().holds("1999-01-01T00:00:00Z"));
}

#[test]
fn run_time_prefers_cli_duration() {
    let (s, e) = (Some("2026-10-07T10:00:00.000Z"), Some("2026-10-07T10:30:00.000Z"));
    assert_eq!(run_time_ms(Some(90_000), s, e), Some(90_000));
    assert_eq!(run_time_ms(None, s, e), Some(30 * 60_000), "older runs fall back to start → end");
    assert_eq!(run_time_ms(None, s, None), None, "still running");
    assert_eq!(run_time_ms(None, e, s), None, "clock skew is ignored");
    assert_eq!(run_time_ms(Some(-5), None, None), None);
    assert_eq!(run_time_ms(None, Some("garbage"), e), None);
}

#[test]
fn rolls_up_per_repo_with_outcomes_and_tokens() {
    let mut a = row(1, "t1", "done", Some("2026-10-07T11:00:00.000Z"));
    a.duration_ms = Some(3_600_000);
    a.num_turns = Some(10);
    a.input_tokens = Some(100);
    a.output_tokens = Some(2_000);
    a.cache_read_tokens = Some(500_000);
    a.cache_creation_tokens = Some(20_000);
    a.cost_usd = Some(2.5);
    let mut b = row(1, "t2", "failed", Some("2026-10-08T11:00:00.000Z"));
    b.duration_ms = Some(600_000);
    b.output_tokens = Some(300);
    let mut c = row(1, "t2", "cancelled", Some("2026-10-08T12:00:00.000Z"));
    c.started_at = Some("2026-10-08T10:00:00.000Z".into()); // 2 h, start → end fallback
    let mut live = row(2, "t3", "working", None);
    live.started_at = Some("2026-10-09T10:00:00.000Z".into());
    let mut old = row(2, "t4", "done", Some("2026-09-01T10:00:00.000Z"));
    old.started_at = Some("2026-09-01T09:00:00.000Z".into());

    let repos = aggregate(&[a, b, c, live, old], &week());
    assert_eq!(repos.len(), 2);
    let r = &repos[0];
    assert_eq!(r.repo, "dossier");
    assert_eq!((r.usage.runs, r.usage.runs_started), (3, 3));
    assert_eq!((r.usage.finished, r.usage.failed, r.usage.stopped), (1, 1, 1));
    assert_eq!(r.usage.run_time_ms, 3_600_000 + 600_000 + 7_200_000);
    assert_eq!((r.usage.timed_runs, r.usage.turns), (3, 10));
    assert_eq!(r.usage.tokens, 100 + 20_000 + 2_000 + 300);
    assert_eq!(r.usage.cache_read_tokens, 500_000);
    assert_eq!(r.usage.cost_usd, Some(2.5));
    assert_eq!(r.busiest.iter().map(|t| t.thread_id.as_str()).collect::<Vec<_>>(), ["t2", "t1"]);
    assert_eq!((r.busiest[0].runs, r.busiest[0].run_time_ms), (2, 7_800_000));

    let p = &repos[1];
    assert_eq!(p.repo, "habits");
    assert_eq!((p.usage.runs, p.usage.runs_started, p.usage.timed_runs), (1, 1, 0));
    assert_eq!(p.usage.cost_usd, None, "no cost recorded stays unknown");
}

#[test]
fn a_run_started_before_the_window_counts_where_it_ended() {
    let mut r = row(1, "t1", "done", Some("2026-10-05T06:00:00.000Z"));
    r.started_at = Some("2026-10-04T23:00:00.000Z".into());
    let repos = aggregate(&[r.clone()], &week());
    assert_eq!((repos[0].usage.runs, repos[0].usage.runs_started), (1, 0));
    let before = aggregate(&[r], &Bounds::between("2026-09-28T04:00:00Z", "2026-10-05T04:00:00Z"));
    assert_eq!((before[0].usage.runs, before[0].usage.runs_started), (0, 1));
    assert_eq!(before[0].usage.run_time_ms, 0);
}

#[test]
fn busiest_keeps_three_threads() {
    let rows: Vec<RunRow> = (0..5)
        .map(|i| {
            let mut r = row(1, &format!("t{i}"), "done", Some("2026-10-07T11:00:00.000Z"));
            r.duration_ms = Some(i * 1_000);
            r
        })
        .collect();
    let repos = aggregate(&rows, &week());
    assert_eq!(repos[0].busiest.iter().map(|t| t.thread_id.as_str()).collect::<Vec<_>>(), ["t4", "t3", "t2"]);
}

#[test]
fn previous_window_attaches_and_keeps_dropped_repos() {
    let cur = RepoUsage { repo_id: 1, repo: "dossier".into(), usage: Totals { run_time_ms: 10, tokens: 5, ..Default::default() }, ..Default::default() };
    let prev = vec![
        RepoUsage { repo_id: 1, repo: "dossier".into(), usage: Totals { run_time_ms: 4, tokens: 8, ..Default::default() }, ..Default::default() },
        RepoUsage { repo_id: 2, repo: "habits".into(), usage: Totals { run_time_ms: 7, ..Default::default() }, ..Default::default() },
        RepoUsage { repo_id: 3, repo: "idle".into(), usage: Totals { runs_started: 1, ..Default::default() }, ..Default::default() },
    ];
    let out = with_previous(vec![cur], &prev);
    assert_eq!(out.len(), 2, "a repo with no usage last time is not added");
    assert_eq!((out[0].prev_run_time_ms, out[0].prev_tokens), (Some(4), Some(8)));
    assert_eq!((out[1].repo.as_str(), out[1].usage.run_time_ms, out[1].prev_run_time_ms), ("habits", 0, Some(7)));
    let fresh = with_previous(vec![RepoUsage { repo_id: 9, ..Default::default() }], &[]);
    assert_eq!(fresh[0].prev_tokens, Some(0));
}

#[test]
fn totals_add_up_and_keep_unknown_cost() {
    let a = RepoUsage { usage: Totals { runs: 2, run_time_ms: 5, tokens: 3, cost_usd: None, ..Default::default() }, ..Default::default() };
    let b = RepoUsage { usage: Totals { runs: 1, run_time_ms: 1, tokens: 4, cost_usd: Some(0.5), ..Default::default() }, ..Default::default() };
    let t = total(&[a.clone(), b]);
    assert_eq!((t.runs, t.run_time_ms, t.tokens, t.cost_usd), (3, 6, 7, Some(0.5)));
    assert_eq!(total(&[a]).cost_usd, None);
    assert_eq!(total(&[]), Totals::default());
}
