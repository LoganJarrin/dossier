use super::*;

fn now() -> DateTime<Utc> {
    parse_instant("2026-10-20T12:00:00Z").unwrap()
}

fn run(id: i64, wf: &str, branch: &str, conclusion: &str, at: &str) -> RunRow {
    RunRow {
        database_id: id,
        name: wf.into(),
        workflow_name: wf.into(),
        head_branch: branch.into(),
        conclusion: conclusion.into(),
        status: "completed".into(),
        created_at: at.into(),
        ..Default::default()
    }
}

fn check(runs: &[RunRow], threads: &[&str], handled: &[i64]) -> Vec<Group> {
    let threads: HashSet<String> = threads.iter().map(|s| s.to_string()).collect();
    let handled: HashSet<i64> = handled.iter().copied().collect();
    let rules = RepoRules { default_branch: "main", thread_branches: &threads, handled: &handled };
    new_failures(runs, &rules, now())
}

#[test]
fn failure_kinds() {
    assert!(is_failure("failure"));
    assert!(is_failure("TIMED_OUT"));
    assert!(is_failure("startup_failure"));
    assert!(!is_failure("cancelled"));
    assert!(!is_failure("success"));
}

#[test]
fn watched_branches() {
    let threads: HashSet<String> = ["dependabot/npm/x".to_string(), "main".to_string()].into();
    assert!(watched_branch("main", "main", &threads));
    assert!(watched_branch("dependabot/cargo/serde-1.0", "main", &threads));
    assert!(!watched_branch("dependabot/npm/x", "main", &threads));
    assert!(!watched_branch("dossier/fix-a1b2", "main", &threads));
    assert!(!watched_branch("feature", "main", &threads));
    assert!(!watched_branch("dependabot/", "main", &threads));
    assert!(!watched_branch("", "main", &threads));
}

#[test]
fn finds_new_failures_on_default_and_dependabot_branches() {
    let runs = vec![
        run(5, "CI", "main", "failure", "2026-10-20T11:00:00Z"),
        run(4, "CI", "main", "failure", "2026-10-20T10:00:00Z"),
        run(3, "CI", "main", "success", "2026-10-20T09:00:00Z"),
        run(2, "CI", "main", "failure", "2026-10-20T08:00:00Z"),
        run(6, "Lint", "dependabot/npm/vite-6", "timed_out", "2026-10-20T07:00:00Z"),
        run(7, "CI", "dossier/fix-a1b2", "failure", "2026-10-20T11:30:00Z"),
        run(8, "CI", "feature", "failure", "2026-10-20T11:30:00Z"),
    ];
    let groups = check(&runs, &["dossier/fix-a1b2"], &[]);
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].workflow, "CI");
    assert_eq!(groups[0].run_ids(), vec![5, 4]);
    assert_eq!(groups[0].latest().database_id, 5);
    assert_eq!(groups[1].branch, "dependabot/npm/vite-6");
}

#[test]
fn skips_fixed_old_handled_and_unfinished_runs() {
    let mut pending = run(9, "Deploy", "main", "", "2026-10-20T11:00:00Z");
    pending.status = "in_progress".into();
    let runs = vec![
        run(5, "CI", "main", "success", "2026-10-20T11:00:00Z"),
        run(4, "CI", "main", "failure", "2026-10-20T10:00:00Z"),
        run(3, "Old", "main", "failure", "2026-10-17T10:00:00Z"),
        run(2, "Seen", "main", "failure", "2026-10-20T10:00:00Z"),
        run(1, "Cancelled", "main", "cancelled", "2026-10-20T10:00:00Z"),
        pending,
    ];
    assert!(check(&runs, &[], &[2]).is_empty());
}

#[test]
fn handled_runs_are_left_out_of_a_group() {
    let runs = vec![
        run(5, "CI", "main", "failure", "2026-10-20T11:00:00Z"),
        run(4, "CI", "main", "failure", "2026-10-20T10:00:00Z"),
    ];
    let groups = check(&runs, &[], &[4]);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].run_ids(), vec![5]);
}

#[test]
fn summary_lines() {
    assert_eq!(summary_line(2, &["notes-ios"]), "2 failed runs in notes-ios");
    assert_eq!(summary_line(1, &["dossier"]), "1 failed run in dossier");
    assert_eq!(summary_line(3, &["a", "b"]), "3 failed runs in 2 repos");
}
