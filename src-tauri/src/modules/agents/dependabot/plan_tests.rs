use super::*;
use crate::modules::agents::dependabot::model::{DepAlert, DepPr};

fn t(s: &str) -> DateTime<Utc> {
    parse_instant(s).unwrap()
}

fn pr(n: i64) -> DepPr {
    DepPr {
        number: n,
        title: format!("Bump x {n}"),
        url: String::new(),
        created_at: String::new(),
        mergeable: "mergeable".into(),
        checks: "passing".into(),
        branch: String::new(),
    }
}

fn alert(n: i64) -> DepAlert {
    DepAlert {
        number: n,
        severity: "high".into(),
        package: "p".into(),
        ecosystem: "npm".into(),
        manifest: "package.json".into(),
        summary: "s".into(),
        ghsa: None,
        patched: None,
        url: String::new(),
    }
}

fn report(prs: &[i64], alerts: &[i64]) -> RepoReport {
    RepoReport {
        repo: "o/r".into(),
        prs: prs.iter().map(|n| pr(*n)).collect(),
        alerts: alerts.iter().map(|n| alert(*n)).collect(),
        ..Default::default()
    }
}

#[test]
fn due_weekly_and_on_first_run() {
    let now = t("2026-10-20T12:00:00Z");
    assert!(is_due(now, None, None));
    assert!(!is_due(now, Some(t("2026-10-14T12:00:01Z")), None));
    assert!(is_due(now, Some(t("2026-10-13T12:00:00Z")), None));
    // A recent ordinary failure holds the retry for a few hours.
    assert!(!is_due(now, None, Some(t("2026-10-20T09:00:00Z"))));
    assert!(is_due(now, None, Some(t("2026-10-20T05:00:00Z"))));
}

#[test]
fn next_due_dates() {
    assert_eq!(next_due(None, None), None);
    assert_eq!(next_due(Some(t("2026-10-13T12:00:00Z")), None), Some(t("2026-10-20T12:00:00Z")));
    assert_eq!(next_due(None, Some(t("2026-10-20T09:00:00Z"))), Some(t("2026-10-20T15:00:00Z")));
    assert_eq!(
        next_due(Some(t("2026-10-10T00:00:00Z")), Some(t("2026-10-20T09:00:00Z"))),
        Some(t("2026-10-20T15:00:00Z"))
    );
}

#[test]
fn repos_match_by_remote_case_insensitively() {
    let repos: Vec<DossierRepo> = vec![
        (1, "notes-app".into(), Some("acme-labs/notes-app".into())),
        (2, "local".into(), None),
        (3, "gitlab".into(), Some("https://gitlab.com/x/y".into())),
    ];
    assert_eq!(match_repo("Acme-Labs/Notes-App", &repos).map(|r| r.0), Some(1));
    assert!(match_repo("octo-dev/dossier", &repos).is_none());
}

#[test]
fn fingerprints_ignore_order_and_resends_wait() {
    let a = report(&[3, 1], &[7]);
    let b = report(&[1, 3], &[7]);
    assert_eq!(fingerprint(&a), "pr1,pr3,alert7");
    assert_eq!(fingerprint(&a), fingerprint(&b));
    let now = t("2026-10-20T12:00:00Z");
    let fp = fingerprint(&a);
    assert!(should_send(&fp, None, None, now));
    assert!(!should_send(&fp, Some(&fp), Some(t("2026-10-19T12:00:00Z")), now));
    assert!(should_send(&fp, Some("pr1"), Some(t("2026-10-19T12:00:00Z")), now));
    assert!(should_send(&fp, Some(&fp), Some(t("2026-10-13T12:00:00Z")), now));
    assert!(!should_send("", None, None, now));
}

#[test]
fn summary_lines() {
    assert_eq!(summary_line(&[]), "No open Dependabot PRs or alerts");
    assert_eq!(summary_line(&[report(&[1, 2], &[]), report(&[3], &[4]), report(&[], &[5])]), "3 PRs and 2 alerts across 3 repos");
    assert_eq!(summary_line(&[report(&[1], &[])]), "1 PR across 1 repo");
    assert_eq!(summary_line(&[report(&[], &[1, 2]), report(&[], &[])]), "2 alerts across 1 repo");
}
