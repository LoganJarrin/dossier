use std::collections::BTreeMap;

use chrono::TimeZone;

use super::*;

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, 12, 12, 0, 0).unwrap()
}

fn mail(id: &str, from: &str, subject: &str, date: &str) -> MailRow {
    MailRow {
        id: id.into(),
        account: "dev@example.com".into(),
        thread_id: format!("t{id}"),
        from_addr: from.into(),
        subject: subject.into(),
        date: date.into(),
        ..Default::default()
    }
}

fn sentry_rule() -> Rule {
    Rule {
        id: 1,
        enabled: true,
        name: "Sentry".into(),
        account: Some("dev@example.com".into()),
        senders: vec!["getsentry.com".into(), "sentry.io".into()],
        subject_regex: None,
        kind: AutomationKind::Sentry,
        repo_id: Some(10),
        project_repos: BTreeMap::new(),
        thread_title: "Sentry Errors".into(),
        model: crate::modules::agents::routing::ModelChoice::Auto,
        last_triggered: None,
        last_error: None,
    }
}

fn vercel_rule() -> Rule {
    Rule {
        id: 2,
        name: "Vercel".into(),
        senders: vec!["vercel.com".into()],
        subject_regex: Some(r"(?i)\bfailed\b".into()),
        kind: AutomationKind::Vercel,
        repo_id: None,
        project_repos: [("notes-web".to_string(), 20), ("fitness-web".to_string(), 20)].into_iter().collect(),
        thread_title: "Vercel Deploys".into(),
        ..sentry_rule()
    }
}

#[test]
fn senders_match_domains_and_addresses() {
    let s = vec!["getsentry.com".to_string(), "ops@vercel.com".to_string()];
    assert!(sender_matches("noreply@md.getsentry.com", &s));
    assert!(sender_matches("Ops@Vercel.com", &s));
    assert!(!sender_matches("notifications@vercel.com", &s));
    assert!(!sender_matches("x@notgetsentry.com", &s));
}

#[test]
fn rules_respect_account_and_subject() {
    let r = vercel_rule();
    let re = Regex::new(r"(?i)\bfailed\b").unwrap();
    let ok = mail("1", "notifications@vercel.com", "Preview deployment failed for notes-web", "2026-10-12T11:00:00Z");
    assert!(rule_matches(&r, Some(&re), &ok));
    let ready = mail("2", "notifications@vercel.com", "Preview deployment ready for notes-web", "2026-10-12T11:00:00Z");
    assert!(!rule_matches(&r, Some(&re), &ready));
    let other_account = MailRow { account: "school@x.edu".into(), ..ok.clone() };
    assert!(!rule_matches(&r, Some(&re), &other_account));
    let any = Rule { account: None, ..r };
    assert!(rule_matches(&any, Some(&re), &other_account));
}

#[test]
fn several_sentry_emails_collapse_into_one_batch() {
    let rows = vec![
        mail("3", "noreply@md.getsentry.com", "FITNESS-IOS-J - 2 new alerts since today", "2026-10-12T11:30:00Z"),
        mail("2", "noreply@md.getsentry.com", "FITNESS-IOS-H - 4 new alerts since Oct. 11, 2026, 6:26 a.m. UTC", "2026-10-12T11:00:00Z"),
        mail("1", "noreply@md.getsentry.com", "FITNESS-IOS-J - App Hang Fully Blocked: App hanging between 3.9 and 4.7 seconds.", "2026-10-12T10:00:00Z"),
        mail("0", "jane@example.com", "Lunch", "2026-10-12T10:00:00Z"),
    ];
    let owned = Rule { project_repos: [("fitness-ios".to_string(), 10)].into_iter().collect(), ..sentry_rule() };
    let p = plan(&[owned], &rows, &HashSet::new(), &HashSet::new(), &Routing::default(), now());
    assert_eq!(p.batches.len(), 1);
    let b = &p.batches[0];
    assert_eq!(b.repo_id, 10);
    let ids: Vec<&str> = b.items.iter().map(|i| i.mail.id.as_str()).collect();
    assert_eq!(ids, vec!["1", "2"], "oldest first; the second J email is a duplicate");
    assert_eq!(p.skips.len(), 1);
    assert_eq!((p.skips[0].message_id.as_str(), p.skips[0].status), ("3", "duplicate"));
}

#[test]
fn handled_recent_and_old_mail_is_left_alone() {
    let rows = vec![
        mail("2", "noreply@md.getsentry.com", "FITNESS-IOS-H - Crash", "2026-10-12T11:00:00Z"),
        mail("1", "noreply@md.getsentry.com", "FITNESS-IOS-K - Crash", "2026-10-09T11:00:00Z"),
        mail("4", "noreply@md.getsentry.com", "FITNESS-IOS-J - Crash", "2026-10-12T11:00:00Z"),
    ];
    let handled: HashSet<_> = [(1, "dev@example.com".to_string(), "4".to_string())].into_iter().collect();
    let recent: HashSet<_> = [(1, "sentry:FITNESS-IOS-H".to_string())].into_iter().collect();
    let p = plan(&[sentry_rule()], &rows, &handled, &recent, &Routing::default(), now());
    assert!(p.batches.is_empty());
    assert_eq!(p.skips.len(), 1, "H was sent within 12 h; K is too old; J was handled");
    assert_eq!(p.skips[0].key, "sentry:FITNESS-IOS-H");
}

#[test]
fn vercel_projects_map_to_repos_or_are_unmapped() {
    let rows = vec![
        mail("3", "notifications@vercel.com", "Production deployment failed for notes-web", "2026-10-12T11:10:00Z"),
        mail("2", "notifications@vercel.com", "Preview deployment failed for mystery-site", "2026-10-12T11:05:00Z"),
        mail("1", "notifications@vercel.com", "Preview deployment ready for notes-web", "2026-10-12T11:00:00Z"),
    ];
    let p = plan(&[vercel_rule()], &rows, &HashSet::new(), &HashSet::new(), &Routing::default(), now());
    assert_eq!(p.batches.len(), 1);
    assert_eq!(p.batches[0].repo_id, 20);
    assert_eq!(p.batches[0].items.len(), 1);
    assert_eq!(p.skips.len(), 1);
    assert_eq!((p.skips[0].message_id.as_str(), p.skips[0].status), ("2", "unmapped"));
    let with_default = Rule { repo_id: Some(30), ..vercel_rule() };
    let p = plan(&[with_default], &rows, &HashSet::new(), &HashSet::new(), &Routing::default(), now());
    let repos: Vec<i64> = p.batches.iter().map(|b| b.repo_id).collect();
    assert_eq!(repos, vec![20], "a project no repository owns never falls back to the default");
    assert_eq!(p.skips[0].status, "unmapped");
}

#[test]
fn disabled_rules_and_bad_patterns_do_nothing() {
    let rows = vec![mail("1", "noreply@md.getsentry.com", "FITNESS-IOS-J - Crash", "2026-10-12T11:00:00Z")];
    let off = Rule { enabled: false, ..sentry_rule() };
    assert_eq!(plan(&[off], &rows, &HashSet::new(), &HashSet::new(), &Routing::default(), now()), Plan::default());
    let broken = Rule { subject_regex: Some("(".into()), ..sentry_rule() };
    assert_eq!(plan(&[broken], &rows, &HashSet::new(), &HashSet::new(), &Routing::default(), now()), Plan::default());
}

#[test]
fn builds_the_quick_check_query() {
    let q = gmail_query(&["vercel.com".into(), "getsentry.com".into(), "vercel.com".into()], 2);
    assert_eq!(q.as_deref(), Some("from:(getsentry.com OR vercel.com) newer_than:2d"));
    assert_eq!(gmail_query(&[], 2), None);
}

#[test]
fn a_digest_without_a_short_id_routes_by_its_body() {
    let row = mail("9", "noreply@md.getsentry.com", "Weekly Report for Fit-Co: October 10th - October 17th", "2026-10-12T11:00:00Z");
    let rules = [sentry_rule()];
    let wanted = needs_body(&rules, std::slice::from_ref(&row), &HashSet::new(), now(), 10);
    assert_eq!(wanted, vec![(row.account.clone(), "9".to_string())]);
    let named = mail("8", "noreply@md.getsentry.com", "FITNESS-IOS-H - App Hang", "2026-10-12T11:00:00Z");
    assert!(needs_body(&rules, &[named], &HashSet::new(), now(), 10).is_empty());
    let routing = Routing {
        repos: vec![crate::modules::agents::mail_auto::routing::RepoSigns {
            repo_id: 42,
            name: "notes-ios".into(),
            projects: vec!["fitness-ios".into()],
            last_commit: 1,
        }],
        bodies: [("9".to_string(), "Project name Errors fitness-ios 32".to_string())].into_iter().collect(),
    };
    let p = plan(&rules, &[row], &HashSet::new(), &HashSet::new(), &routing, now());
    assert_eq!(p.batches[0].repo_id, 42);
    assert!(p.batches[0].items[0].why.as_deref().unwrap_or("").contains("fitness-ios"));
}
