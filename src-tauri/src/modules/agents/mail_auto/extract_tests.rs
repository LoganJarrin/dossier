use super::*;

#[test]
fn sentry_issue_subject() {
    let f = sentry("FITNESS-IOS-J - App Hang Fully Blocked: App hanging between 3.9 and 4.7 seconds.", "");
    assert_eq!(f.short_id.as_deref(), Some("FITNESS-IOS-J"));
    assert_eq!(f.project.as_deref(), Some("fitness-ios"));
    assert_eq!(f.title, "App Hang Fully Blocked: App hanging between 3.9 and 4.7 seconds.");
    assert_eq!(f.alert, "issue");
    assert_eq!(f.link, None);
}

#[test]
fn sentry_digest_subject() {
    let f = sentry("FITNESS-IOS-H - 4 new alerts since Oct. 11, 2026, 6:26 a.m. UTC", "");
    assert_eq!(f.short_id.as_deref(), Some("FITNESS-IOS-H"));
    assert_eq!(f.alert, "4 new alerts");
    assert_eq!(sentry("X-1 - 1 new alert since today", "").alert, "1 new alert");
}

#[test]
fn sentry_link_from_snippet() {
    let f = sentry("FITNESS-IOS-J - Crash", "View on Sentry: https://fitness.sentry.io/issues/6123456789/?referrer=alert_email. More");
    assert_eq!(f.link.as_deref(), Some("https://fitness.sentry.io/issues/6123456789/?referrer=alert_email"));
    assert_eq!(f.issue_id.as_deref(), Some("6123456789"));
}

#[test]
fn sentry_without_short_id_keeps_the_subject() {
    let f = sentry("Weekly report for fitness", "");
    assert_eq!((f.short_id, f.project), (None, None));
    assert_eq!(f.title, "Weekly report for fitness");
}

#[test]
fn vercel_failed_deployments() {
    let p = vercel("Preview deployment failed for notes-web", "");
    assert_eq!(p.project.as_deref(), Some("notes-web"));
    assert_eq!(p.environment.as_deref(), Some("preview"));
    assert_eq!(p.state.as_deref(), Some("failed"));
    let prod = vercel("Production deployment failed for notes-web", "");
    assert_eq!(prod.environment.as_deref(), Some("production"));
}

#[test]
fn vercel_details_from_snippet() {
    let v = vercel(
        "Preview deployment failed for fitness-web",
        "Branch: feat/login · Commit: 1a2b3c4d fix auth. Inspect https://vercel.com/acme/fitness-web/dpl_AbC123xyz.",
    );
    assert_eq!(v.branch.as_deref(), Some("feat/login"));
    assert_eq!(v.commit.as_deref(), Some("1a2b3c4d"));
    assert_eq!(v.deployment_id.as_deref(), Some("dpl_AbC123xyz"));
    assert_eq!(v.link.as_deref(), Some("https://vercel.com/acme/fitness-web/dpl_AbC123xyz"));
    assert_eq!(vercel("Deployment canceled for app", "").state.as_deref(), Some("canceled"));
    assert_eq!(vercel("Production deployment ready for app", "").state.as_deref(), Some("ready"));
}

#[test]
fn dedupe_keys() {
    let date = "2026-10-12T06:26:40Z";
    let j = extract(AutomationKind::Sentry, "FITNESS-IOS-J - App Hang", "");
    assert_eq!(dedupe_key(&j, "", date, "m1"), "sentry:FITNESS-IOS-J");
    let digest_a = extract(AutomationKind::Sentry, "4 new alerts since noon", "");
    let digest_b = extract(AutomationKind::Sentry, "5 new alerts since noon", "");
    assert_eq!(dedupe_key(&digest_a, "4 new alerts since noon", date, "m1"), dedupe_key(&digest_b, "5 new alerts since noon", date, "m2"));
    let v = extract(AutomationKind::Vercel, "Preview deployment failed for notes-web", "");
    assert_eq!(dedupe_key(&v, "", date, "m1"), "vercel:notes-web:preview:failed:2026-10-12T06");
    let with_dpl = extract(AutomationKind::Vercel, "Production deployment failed for notes-web", "dpl_Zz9988aa");
    assert_eq!(dedupe_key(&with_dpl, "", date, "m1"), "vercel:notes-web:production:dpl_Zz9988aa");
    assert_eq!(dedupe_key(&Facts::Generic, "x", date, "m7"), "mail:m7");
}
