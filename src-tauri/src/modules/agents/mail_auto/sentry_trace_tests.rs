use serde_json::json;

use super::*;
use crate::modules::agents::mail_auto::extract::extract;
use crate::modules::agents::mail_auto::model::AutomationKind;
use crate::modules::integrations::mail::model::MailRow;

fn item(id: &str, subject: &str, snippet: &str) -> Item {
    let mail = MailRow { id: id.into(), subject: subject.into(), snippet: snippet.into(), ..Default::default() };
    Item { facts: extract(AutomationKind::Sentry, subject, snippet), key: id.into(), mail, why: None }
}

#[test]
fn links_give_org_and_issue() {
    let text = "a https://acme.sentry.io/issues/42/?ref=x b https://sentry.io/organizations/beta/issues/7/ c https://us.sentry.io/issues/9/";
    assert_eq!(
        links_in(text),
        vec![(Some("acme".into()), "42".into()), (Some("beta".into()), "7".into()), (None, "9".into())]
    );
}

#[test]
fn targets_use_short_ids_then_digest_links_without_repeats() {
    let items = vec![
        item("1", "NOTES-IOS-J - App Hang Fully Blocked", "https://acme.sentry.io/issues/42/"),
        item("2", "NOTES-IOS-J - App Hang Fully Blocked", ""),
        item("3", "Weekly report for acme", ""),
    ];
    let bodies = HashMap::from([(
        "3".to_string(),
        "https://acme.sentry.io/issues/42/ https://acme.sentry.io/issues/43/ https://acme.sentry.io/issues/43/".to_string(),
    )]);
    let got = targets(&items, &bodies);
    assert_eq!(got.len(), 2);
    assert_eq!(got[0], Target { org: Some("acme".into()), issue_id: Some("42".into()), short_id: Some("NOTES-IOS-J".into()) });
    assert_eq!(got[1], Target { org: Some("acme".into()), issue_id: Some("43".into()), short_id: None });
    assert_eq!(got[0].label(), "NOTES-IOS-J");
    assert_eq!(got[1].label(), "issue 43");
}

#[test]
fn targets_are_capped() {
    let body = (0..20).map(|n| format!("https://acme.sentry.io/issues/{n}/ ")).collect::<String>();
    let items = vec![item("d", "Weekly report", "")];
    let bodies = HashMap::from([("d".to_string(), body)]);
    assert_eq!(targets(&items, &bodies).len(), MAX_ISSUES);
}

fn frame(func: &str, file: &str, line: u64, app: bool) -> Value {
    json!({"function": func, "filename": file, "lineNo": line, "inApp": app})
}

#[test]
fn exception_event_reads_newest_first_with_app_frames_marked() {
    let event = json!({
        "eventID": "abc123",
        "title": "App Hanging: App hanging for at least 2000 ms.",
        "dateCreated": "2026-10-20T18:05:09Z",
        "tags": [{"key": "release", "value": "1.4 (52)"}, {"key": "os", "value": "iOS 18.1"}, {"key": "user", "value": "x"}],
        "entries": [
            {"type": "exception", "data": {"values": [{
                "type": "App Hanging", "value": "App hanging for at least 2000 ms.",
                "stacktrace": {"frames": [
                    frame("start", "dyld", 1, false),
                    frame("CalendarSync.save()", "CalendarSync.swift", 88, true),
                    frame("-[EKEventStore saveEvent:]", "EventKit", 0, false),
                ]}
            }]}},
            {"type": "breadcrumbs", "data": {"values": [
                {"timestamp": "2026-10-20T18:05:01Z", "category": "ui.lifecycle", "message": "viewDidAppear"}
            ]}}
        ]
    });
    let text = format_event("NOTES-IOS-J", &event);
    assert!(text.starts_with("── NOTES-IOS-J · App Hanging: App hanging for at least 2000 ms. ──"));
    assert!(text.contains("Latest event abc123 at 6:05:09 PM UTC"));
    assert!(text.contains("Tags: release 1.4 (52) · os iOS 18.1"));
    assert!(!text.contains("user x"));
    assert!(text.contains("Exception: App Hanging: App hanging for at least 2000 ms."));
    let save = text.find("★ CalendarSync.save() at CalendarSync.swift:88").expect("app frame");
    let ek = text.find("-[EKEventStore saveEvent:]").expect("system frame");
    let dyld = text.find("start at dyld:1").expect("bottom frame");
    assert!(ek < save && save < dyld, "newest call first");
    assert!(text.contains("  6:05:01 PM UTC ui.lifecycle: viewDidAppear"));
}

#[test]
fn threads_are_used_when_the_exception_has_no_stack() {
    let event = json!({
        "title": "Watchdog",
        "entries": [
            {"type": "exception", "data": {"values": [{"type": "Watchdog", "value": "killed"}]}},
            {"type": "threads", "data": {"values": [
                {"id": 3, "name": "worker", "stacktrace": {"frames": [frame("w", "W.swift", 1, true)]}},
                {"id": 0, "name": "com.apple.main-thread", "crashed": true, "stacktrace": {"frames": [frame("m", "M.swift", 2, true)]}}
            ]}}
        ]
    });
    let text = format_event("issue 9", &event);
    assert!(text.contains("Stack of com.apple.main-thread"));
    assert!(text.contains("★ m at M.swift:2"));
    assert!(!text.contains("W.swift"));
}

#[test]
fn long_stacks_keep_app_frames_and_count_the_rest() {
    let mut frames: Vec<Value> = (0..100).map(|n| frame(&format!("sys{n}"), "libsystem", n, false)).collect();
    frames.insert(10, frame("deepAppCode", "App.swift", 5, true));
    let lines = stack_lines(&json!({ "frames": frames }));
    assert!(lines.iter().any(|l| l.contains("deepAppCode")));
    assert_eq!(lines.len(), TOP_FRAMES + 2);
    assert!(lines.last().unwrap().contains("92 more frames not shown"));
}

#[test]
fn truncate_cuts_at_a_line() {
    let text = "aaaa\nbbbb\ncccc";
    assert_eq!(truncate(text, 100), text);
    assert_eq!(truncate(text, 12), "aaaa\nbbbb\n  … (cut to keep the message short)");
}
