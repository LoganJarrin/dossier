use super::*;

fn msg(from: &str, subject: &str) -> MailRow {
    MailRow {
        id: "m".into(),
        account: "me@gmail.com".into(),
        thread_id: "t".into(),
        from_name: "Someone".into(),
        from_addr: from.into(),
        subject: subject.into(),
        ..Default::default()
    }
}

fn labels(mut m: MailRow, l: &[&str]) -> MailRow {
    m.labels = l.iter().map(|s| s.to_string()).collect();
    m
}

fn bulk(mut m: MailRow) -> MailRow {
    m.is_newsletter = true;
    m
}

fn to_me(mut m: MailRow) -> MailRow {
    m.to_me = true;
    m
}

fn file(m: &MailRow) -> Placement {
    file_with(m, &[], &[])
}

fn file_with(m: &MailRow, rules: &[Rule], school: &[&str]) -> Placement {
    let school: Vec<String> = school.iter().map(|s| s.to_string()).collect();
    classify(m, &Context { rules, school_domains: &school })
}

fn rule(id: i64, pattern: &str, folder: &str) -> Rule {
    Rule { id, pattern: pattern.into(), folder: folder.into() }
}

#[test]
fn people_writing_directly_are_important() {
    assert_eq!(file(&to_me(msg("jane@example.com", "Lunch?"))).folder, IMPORTANT);
    assert_eq!(file(&labels(msg("jane@example.com", "Hi"), &["CATEGORY_PERSONAL"])).folder, IMPORTANT);
    // A person who did not write to the owner and Gmail does not call personal.
    assert_eq!(file(&msg("jane@example.com", "Hi")).folder, OTHER);
    // Automated senders never count as people, even when addressed to the owner.
    assert_eq!(file(&to_me(msg("noreply@example.com", "Hi"))).folder, OTHER);
}

#[test]
fn github_mail_is_grouped_by_repo() {
    let mut m = msg("notifications@github.com", "Re: [acme/web] Fix login (PR #12)");
    m.list_id = Some("\"acme/web\" <web.acme.github.com>".into());
    let p = file(&m);
    assert_eq!(p.folder, GITHUB);
    assert_eq!(p.group.as_deref(), Some("acme/web"));

    let m = msg("noreply@github.com", "[acme/api] Run failed: CI - main");
    assert_eq!(file(&m).group.as_deref(), Some("acme/api"));
    assert_eq!(file(&msg("noreply@github.com", "Your weekly digest")).group, None);
}

#[test]
fn parses_repo_from_list_id_variants() {
    assert_eq!(github_repo(Some("acme/web <web.acme.github.com>"), "").as_deref(), Some("acme/web"));
    assert_eq!(github_repo(Some("<my.repo.acme.github.com>"), "").as_deref(), Some("acme/my.repo"));
    assert_eq!(github_repo(None, "Re: [o/r] x").as_deref(), Some("o/r"));
    assert_eq!(github_repo(None, "[GitHub] A third-party app was added"), None);
}

#[test]
fn sign_in_codes_beat_the_sender_folder() {
    assert_eq!(file(&msg("noreply@github.com", "[GitHub] Please verify your device")).folder, RECEIPTS);
    assert_eq!(file(&msg("no-reply@accounts.google.com", "Security alert")).folder, RECEIPTS);
    assert_eq!(file(&msg("noreply@vercel.com", "Your Vercel verification code")).folder, RECEIPTS);
    // A person mentioning a code is still a person.
    assert_eq!(file(&to_me(msg("jane@example.com", "The verification code didn't work"))).folder, IMPORTANT);
}

#[test]
fn dev_services_are_recognised() {
    for (from, subject) in [
        ("notifications@vercel.com", "Deployment failed"),
        ("hello@convex.dev", "New in Convex"),
        ("no-reply@em.sentry.io", "New issue"),
        ("support@npmjs.com", "Package published"),
        ("no_reply@email.apple.com", "App Store Connect: Your submission was accepted"),
        ("billing@anthropic.com", "Usage update"),
        ("noreply@posthog.com", "Weekly report"),
        ("CloudPlatform-noreply@google.com", "[Action required] Google Cloud billing"),
    ] {
        assert_eq!(file(&msg(from, subject)).folder, DEV, "{from}");
    }
    // Apple mail that is not developer mail is not filed as dev.
    assert_ne!(file(&msg("news@insideapple.apple.com", "New iPhone")).folder, DEV);
}

#[test]
fn receipts_need_an_automated_sender() {
    assert_eq!(file(&msg("orders@shop.example", "Your order #1234 has shipped")).folder, RECEIPTS);
    assert_eq!(file(&msg("no_reply@email.apple.com", "Your receipt from Apple.")).folder, RECEIPTS);
    assert_eq!(file(&to_me(msg("jane@example.com", "receipt from dinner"))).folder, IMPORTANT);
}

#[test]
fn school_platforms_and_domains() {
    assert_eq!(file(&msg("no-reply@classroom.google.com", "New assignment: Essay")).folder, SCHOOL);
    let mut c = msg("x@y.com", "Due tomorrow");
    c.from_name = "Ms Smith (Classroom)".into();
    assert_eq!(file(&c).folder, SCHOOL);
    let school = ["school.org"];
    assert_eq!(file_with(&msg("teacher@school.org", "Quiz moved"), &[], &school).folder, IMPORTANT);
    assert_eq!(file_with(&msg("teacher@mail.school.org", "Quiz"), &[], &school).folder, IMPORTANT);
    assert_eq!(file_with(&bulk(msg("office@school.org", "Bulletin")), &[], &school).folder, SCHOOL);
    assert_eq!(file_with(&msg("noreply@school.org", "Grades posted"), &[], &school).folder, SCHOOL);
    assert_eq!(file(&msg("teacher@school.org", "Quiz")).folder, OTHER, "without the setting it is unknown");
}

#[test]
fn bulk_social_and_promotions() {
    assert_eq!(file(&bulk(msg("weekly@substack.com", "Issue 42"))).folder, NEWSLETTERS);
    assert_eq!(file(&labels(msg("deals@shop.example", "50% off"), &["CATEGORY_PROMOTIONS"])).folder, PROMOTIONS);
    assert_eq!(file(&msg("messages-noreply@linkedin.com", "You appeared in 3 searches")).folder, SOCIAL);
    assert_eq!(file(&labels(msg("a@forum.example", "New reply"), &["CATEGORY_SOCIAL"])).folder, SOCIAL);
    assert_eq!(file(&labels(msg("list@groups.example", "Thread"), &["CATEGORY_FORUMS"])).folder, NEWSLETTERS);
    let mut p = msg("team@app.example", "Release notes");
    p.bulk = true;
    assert_eq!(file(&p).folder, NEWSLETTERS);
}

#[test]
fn owner_rules_beat_built_ins_and_most_specific_wins() {
    let rules = [rule(1, "github.com", "c_work"), rule(2, "notifications@github.com", PROMOTIONS), rule(3, "com", OTHER)];
    assert_eq!(file_with(&msg("notifications@github.com", "x"), &rules, &[]).folder, PROMOTIONS);
    assert_eq!(file_with(&msg("noreply@github.com", "x"), &rules, &[]).folder, "c_work");
    assert_eq!(file_with(&to_me(msg("jane@example.com", "x")), &rules, &[]).folder, OTHER);
    let school_rule = [rule(4, "school.org", NEWSLETTERS)];
    assert_eq!(file_with(&msg("t@school.org", "x"), &school_rule, &["school.org"]).folder, NEWSLETTERS);
    // A rule into GitHub still finds the repo.
    let gh = [rule(5, "ci.example", GITHUB)];
    assert_eq!(file_with(&msg("bot@ci.example", "[a/b] green"), &gh, &[]).group.as_deref(), Some("a/b"));
}

#[test]
fn rule_lookup() {
    let rules = [rule(1, "example.com", "a"), rule(2, "mail.example.com", "b")];
    assert_eq!(rule_for("x@mail.example.com", &rules).map(|r| r.id), Some(2));
    assert_eq!(rule_for("X@Example.com", &rules).map(|r| r.id), Some(1));
    assert!(rule_for("x@notexample.com", &rules).is_none());
}

#[test]
fn builtin_table_is_consistent() {
    assert_eq!(BUILTIN[0].id, IMPORTANT);
    assert_eq!(grouping_of(GITHUB), Grouping::GitHubItem);
    assert_eq!(grouping_of("c_custom"), Grouping::Thread);
    assert!(builtin(PROMOTIONS).is_some_and(|f| f.hidden));
}

#[test]
fn sentry_and_vercel_alerts_file_into_dev_by_service() {
    let mut sentry = msg("noreply@md.getsentry.com", "FITNESS-IOS-J - App Hang Fully Blocked: App hanging between 3.9 and 4.7 seconds.");
    sentry.is_newsletter = true;
    sentry.bulk = true;
    let p = file(&sentry);
    assert_eq!((p.folder.as_str(), p.group.as_deref()), (DEV, Some("Sentry")));
    let alerts = bulk(msg("noreply@md.getsentry.com", "FITNESS-IOS-H - 4 new alerts since Oct. 11, 2026, 6:26 a.m. UTC"));
    assert_eq!(file(&alerts).folder, DEV);
    assert_eq!(file(&bulk(msg("alerts@sentry.io", "New issue"))).group.as_deref(), Some("Sentry"));
    for subject in ["Preview deployment failed for notes-web", "Production deployment failed for notes-web"] {
        let p = file(&bulk(msg("notifications@vercel.com", subject)));
        assert_eq!((p.folder.as_str(), p.group.as_deref()), (DEV, Some("Vercel")), "{subject}");
    }
    // An owner rule into Dev & services still names the service.
    let rules = [rule(9, "getsentry.com", DEV)];
    assert_eq!(file_with(&sentry, &rules, &[]).group.as_deref(), Some("Sentry"));
}

#[test]
fn github_is_nested_under_dev() {
    assert_eq!(children_of(DEV), vec![GITHUB]);
    assert!(children_of(IMPORTANT).is_empty());
    let dev_at = BUILTIN.iter().position(|f| f.id == DEV).unwrap();
    assert_eq!(BUILTIN[dev_at + 1].id, GITHUB, "a child follows its parent in rail order");
    assert_eq!(builtin(GITHUB).and_then(|f| f.parent), Some(DEV));
}
