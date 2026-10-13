use super::*;
use crate::core::db::Db;

fn db() -> Db {
    let db = Db::open_in_memory().unwrap();
    db.migrate(crate::modules::MIGRATIONS)
        .unwrap();
    db
}

fn add_repo(c: &Connection, name: &str) -> i64 {
    c.execute("INSERT INTO agents_repos(name, path) VALUES (?1, ?2)", params![name, format!("/r/{name}")]).unwrap();
    c.last_insert_rowid()
}

fn input(repo: Option<i64>) -> RuleInput {
    RuleInput {
        id: None,
        enabled: true,
        name: " Sentry ".into(),
        account: Some(" Me@Gmail.com ".into()),
        senders: vec!["MD.GetSentry.com".into(), "".into(), "md.getsentry.com".into(), "@sentry.io".into()],
        subject_regex: Some("  ".into()),
        kind: AutomationKind::Sentry,
        repo_id: repo,
        project_repos: BTreeMap::new(),
        thread_title: "Sentry Errors".into(),
        model: ModelChoice::Auto,
    }
}

#[test]
fn validation_normalises_and_refuses_bad_input() {
    db().with(|c| {
        let repo = add_repo(c, "FitnessApp");
        let ok = validate(c, input(Some(repo)))?;
        assert_eq!(ok.name, "Sentry");
        assert_eq!(ok.account.as_deref(), Some("me@gmail.com"));
        assert_eq!(ok.senders, vec!["md.getsentry.com", "sentry.io"]);
        assert_eq!(ok.subject_regex, None);
        assert!(validate(c, RuleInput { senders: vec![], ..input(Some(repo)) }).is_err());
        assert!(validate(c, RuleInput { subject_regex: Some("(".into()), ..input(Some(repo)) }).is_err());
        assert!(validate(c, RuleInput { repo_id: Some(999), ..input(Some(repo)) }).is_err());
        assert!(validate(c, input(None)).is_err(), "an enabled rule needs a repository");
        assert!(validate(c, RuleInput { enabled: false, ..input(None) }).is_ok());
        let bad_project = RuleInput { project_repos: [("bad name".to_string(), repo)].into_iter().collect(), ..input(Some(repo)) };
        assert!(validate(c, bad_project).is_err());
        Ok(())
    })
    .unwrap();
}

#[test]
fn rules_round_trip_and_toggle() {
    db().with(|c| {
        let repo = add_repo(c, "FitnessApp");
        let id = save_rule(c, &validate(c, input(Some(repo)))?)?;
        let r = get_rule(c, id)?;
        assert!(r.enabled);
        assert_eq!(r.senders, vec!["md.getsentry.com", "sentry.io"]);
        set_enabled(c, id, false)?;
        assert!(enabled_rules(c)?.is_empty());
        let edited = RuleInput { id: Some(id), thread_title: "Crashes".into(), ..validate(c, input(Some(repo)))? };
        save_rule(c, &edited)?;
        assert_eq!(get_rule(c, id)?.thread_title, "Crashes");
        set_outcome(c, id, Some("repo disabled"))?;
        assert_eq!(get_rule(c, id)?.last_error.as_deref(), Some("repo disabled"));
        set_outcome(c, id, None)?;
        let r = get_rule(c, id)?;
        assert!(r.last_error.is_none() && r.last_triggered.is_some());
        delete_rule(c, id)?;
        assert!(get_rule(c, id).is_err());
        Ok(())
    })
    .unwrap();
}

#[test]
fn trigger_log_dedupes_and_marks() {
    db().with(|c| {
        let repo = add_repo(c, "FitnessApp");
        let id = save_rule(c, &validate(c, input(Some(repo)))?)?;
        let entry = LogEntry { rule_id: id, account: "me@gmail.com", message_id: "m1", key: "sentry:A-1", status: "sent", thread_id: None, subject: "A-1 - x" };
        log(c, &entry)?;
        log(c, &entry)?;
        log(c, &LogEntry { message_id: "m2", status: "duplicate", ..entry })?;
        let h = handled(c, &["m1".into(), "m2".into(), "m3".into()])?;
        assert_eq!(h.len(), 2);
        assert!(h.contains(&(id, "me@gmail.com".into(), "m1".into())));
        assert_eq!(recent_keys(c)?, [(id, "sentry:A-1".to_string())].into_iter().collect());
        assert_eq!(handled_ids(c, "me@gmail.com")?.len(), 2);
        let marks = sent_marks(c)?;
        assert_eq!(marks.len(), 2);
        assert_eq!(marks[0].rule_name, "Sentry");
        c.execute("UPDATE agents_mail_triggers SET created_at = '2000-01-01T00:00:00Z'", [])?;
        assert!(recent_keys(c)?.is_empty());
        assert_eq!(prune(c)?, 2);
        Ok(())
    })
    .unwrap();
}

const OWNER: &str = "owner@example.com";

fn preset(name: &str, kind: &str, repo: &str, projects: &[(&str, &str)]) -> MailPreset {
    MailPreset {
        name: name.into(),
        kind: kind.into(),
        senders: vec![format!("{kind}.example")],
        subject_regex: (kind == "vercel").then(|| r"(?i)\bfailed\b".to_string()),
        repo: Some(repo.into()),
        projects: projects.iter().map(|(p, r)| (p.to_string(), r.to_string())).collect(),
        thread_title: format!("{name} thread"),
        model: "auto".into(),
    }
}

fn presets() -> Vec<MailPreset> {
    vec![
        preset("Sentry errors", "sentry", "api", &[]),
        preset("Vercel deploy failures", "vercel", "web", &[("web-prod", "web"), ("docs-prod", "docs")]),
    ]
}

#[test]
fn presets_seed_once_and_enable_for_the_owner_account() {
    db().with(|c| {
        let api = add_repo(c, "api");
        let web = add_repo(c, "web");
        crate::modules::integrations::accounts::store::upsert_account(c, OWNER, "#111111")?;
        assert_eq!(seed_presets(c, &presets(), Some(OWNER))?, 2);
        assert_eq!(seed_presets(c, &presets(), Some(OWNER))?, 0, "seeded once, even if the owner deletes them later");
        let rules = list_rules(c)?;
        let sentry = rules.iter().find(|r| r.kind == AutomationKind::Sentry).unwrap();
        assert!(sentry.enabled);
        assert_eq!((sentry.repo_id, sentry.thread_title.as_str()), (Some(api), "Sentry errors thread"));
        assert_eq!(sentry.account.as_deref(), Some(OWNER));
        assert_eq!(sentry.senders, ["sentry.example"]);
        assert_eq!(sentry.model, ModelChoice::Auto);
        let vercel = rules.iter().find(|r| r.kind == AutomationKind::Vercel).unwrap();
        assert!(vercel.enabled);
        assert_eq!(vercel.repo_id, Some(web));
        assert_eq!(vercel.project_repos.get("web-prod"), Some(&web));
        assert_eq!(vercel.project_repos.get("docs-prod"), None, "its repository is not registered");
        assert_eq!(vercel.subject_regex.as_deref(), Some(r"(?i)\bfailed\b"));
        Ok(())
    })
    .unwrap();
}

#[test]
fn presets_stay_off_without_the_account() {
    db().with(|c| {
        add_repo(c, "api");
        seed_presets(c, &presets(), Some(OWNER))?;
        let rules = list_rules(c)?;
        assert_eq!(rules.len(), 2);
        assert!(rules.iter().all(|r| !r.enabled && r.account.is_none()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn presets_without_an_owner_email_or_list_still_seed_once() {
    db().with(|c| {
        add_repo(c, "api");
        assert_eq!(seed_presets(c, &presets(), None)?, 2);
        assert!(list_rules(c)?.iter().all(|r| !r.enabled && r.account.is_none()));
        Ok(())
    })
    .unwrap();
    db().with(|c| {
        assert_eq!(seed_presets(c, &[], Some(OWNER))?, 0);
        assert_eq!(seed_presets(c, &presets(), Some(OWNER))?, 0, "an empty list still marks seeding done");
        Ok(())
    })
    .unwrap();
}

#[test]
fn presets_with_an_unknown_kind_are_skipped() {
    db().with(|c| {
        let mut odd = presets();
        odd[0].kind = "slack".into();
        assert_eq!(seed_presets(c, &odd, None)?, 1);
        Ok(())
    })
    .unwrap();
}

/// Every kind and model core::personal accepts parses here.
#[test]
fn personal_config_kinds_and_models_parse() {
    for k in ["sentry", "vercel", "generic"] {
        assert!(k.parse::<AutomationKind>().is_ok(), "{k}");
    }
    for m in ["auto", "opus", "fable"] {
        assert!(m.parse::<ModelChoice>().is_ok(), "{m}");
    }
}

/// The built-in example's presets seed (its repository registered).
#[test]
fn the_example_presets_seed() {
    let example = crate::core::personal::example();
    db().with(|c| {
        for r in &example.repos {
            add_repo(c, &r.name);
        }
        assert_eq!(seed_presets(c, &example.mail_presets, example.owner.email.as_deref())?, example.mail_presets.len());
        Ok(())
    })
    .unwrap();
}
