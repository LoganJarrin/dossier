use std::collections::BTreeMap;

use super::*;
use crate::modules::agents::mail_auto::extract::{sentry, vercel};
use crate::modules::agents::mail_auto::model::AutomationKind;

fn rule(repo_id: Option<i64>, map: &[(&str, i64)]) -> Rule {
    Rule {
        id: 1,
        enabled: true,
        name: "Sentry errors".into(),
        account: None,
        senders: vec!["getsentry.com".into()],
        subject_regex: None,
        kind: AutomationKind::Sentry,
        repo_id,
        project_repos: map.iter().map(|(k, v)| (k.to_string(), *v)).collect::<BTreeMap<_, _>>(),
        thread_title: "Sentry Errors".into(),
        model: crate::modules::agents::routing::ModelChoice::Auto,
        last_triggered: None,
        last_error: None,
    }
}

fn signs(repo_id: i64, name: &str, projects: &[&str], last_commit: i64) -> RepoSigns {
    RepoSigns { repo_id, name: name.into(), projects: projects.iter().map(|p| p.to_string()).collect(), last_commit }
}

/// FitnessApp (archived, July) and notes-ios (live) both declare fitness-ios.
fn repos() -> Vec<RepoSigns> {
    vec![
        signs(1, "fitness", &["fitness-ios"], 1_784_700_000),
        signs(2, "notes-app", &["fitness-web"], 1_791_800_000),
        signs(3, "notes-ios", &["fitness-ios"], 1_791_800_000),
        signs(4, "notes-android", &["fitness-android"], 1_785_200_000),
        signs(7, "drone-tracker", &[], 1_788_000_000),
    ]
}

#[test]
fn reads_projects_from_grep_lines() {
    let out = "NotesApp.xcodeproj/project.pbxproj:  export SENTRY_ORG=fit-co\\n  export SENTRY_PROJECT=fitness-ios\\n\n\
               next.config.mjs:  project: \"fitness-web\",\n\
               app/build.gradle:  project: \"not-sentry\",\n\
               App.kt:        // Inbox: https://fit-co.sentry.io/projects/fitness-android/\n\
               sentry.properties:defaults.project=Notes-Props\n";
    assert_eq!(projects_from_grep(out), vec!["fitness-ios", "fitness-web", "fitness-android", "notes-props"]);
    assert_eq!(vercel_project(r#"{"projectId":"prj_1","projectName":"Habits"}"#), Some("habits".into()));
    assert_eq!(vercel_project("{}"), None);
}

#[test]
fn whole_name_mentions_only() {
    assert_eq!(mentions("fitness-ios-3 and fitness-ios-j", "fitness-ios"), 2);
    assert_eq!(mentions("xfitness-ios", "fitness-ios"), 0);
    assert_eq!(mentions("fitness-iosx", "fitness-ios"), 0);
    assert_eq!(mentions("old-fitness-ios", "fitness-ios"), 0);
    assert_eq!(mentions("(fitness-ios)", "fitness-ios"), 1);
}

#[test]
fn a_short_id_goes_to_the_live_repo_that_declares_it() {
    let f = Facts::Sentry(sentry("FITNESS-IOS-J - App Hang Fully Blocked", ""));
    let r = route(&rule(Some(1), &[]), &f, "FITNESS-IOS-J - App Hang Fully Blocked", &repos()).unwrap();
    assert_eq!(r.repo_id, 3);
    assert!(r.why.contains("fitness-ios") && r.why.contains("most recently active of 2"), "{}", r.why);
}

#[test]
fn a_weekly_report_routes_on_the_projects_in_its_body() {
    let subject = "Weekly Report for Fit-Co: October 10th, 2026 - October 17th, 2026";
    let f = Facts::Sentry(sentry(subject, ""));
    let text = format!("{subject}\nProject name Errors New Issues fitness-ios 32 6 fitness-web 1 0");
    assert_eq!(route(&rule(Some(1), &[]), &f, &text, &repos()).map(|r| r.repo_id), Some(3));
    let android = format!("{subject}\nfitness-android 4 2 fitness-android");
    assert_eq!(route(&rule(Some(1), &[]), &f, &android, &repos()).map(|r| r.repo_id), Some(4));
}

#[test]
fn the_rule_map_wins_and_the_default_is_last() {
    let f = Facts::Sentry(sentry("FITNESS-IOS-J - hang", ""));
    let mapped = route(&rule(Some(1), &[("fitness-ios", 7)]), &f, "FITNESS-IOS-J - hang", &repos()).unwrap();
    assert_eq!(mapped.repo_id, 7);
    let unknown = Facts::Sentry(sentry("Something happened", ""));
    let r = route(&rule(Some(1), &[]), &unknown, "Something happened", &repos()).unwrap();
    assert_eq!(r.repo_id, 1);
    assert!(r.why.contains("default"));
    assert_eq!(route(&rule(None, &[]), &unknown, "Something happened", &repos()), None);
}

#[test]
fn a_project_no_repo_owns_is_skipped_not_defaulted() {
    let f = Facts::Vercel(vercel("Preview deployment failed for flipwise", ""));
    assert_eq!(route(&rule(Some(2), &[]), &f, "Preview deployment failed for flipwise", &repos()), None);
    let s = Facts::Sentry(sentry("FLIPWISE-WEB-1 - TypeError", ""));
    assert_eq!(route(&rule(Some(1), &[]), &s, "FLIPWISE-WEB-1 - TypeError", &repos()), None);
}

#[test]
fn a_vercel_project_named_like_a_repo_goes_there() {
    let f = Facts::Vercel(vercel("Preview deployment failed for drone-tracker", ""));
    assert_eq!(route(&rule(Some(2), &[]), &f, "Preview deployment failed for drone-tracker", &repos()).map(|r| r.repo_id), Some(7));
    let web = Facts::Vercel(vercel("Production deployment failed for fitness-web", ""));
    assert_eq!(route(&rule(None, &[]), &web, "Production deployment failed for fitness-web", &repos()).map(|r| r.repo_id), Some(2));
}
