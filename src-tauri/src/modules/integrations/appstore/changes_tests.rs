use super::*;
use crate::modules::integrations::appstore::model::{AppInfo, BuildInfo, VersionInfo};

fn snap(version: Option<(&str, &str, &str)>, build: Option<(&str, &str)>) -> AppSnapshot {
    AppSnapshot {
        app: AppInfo { id: "6478123456".into(), name: "NotesApp".into(), ..Default::default() },
        version: version.map(|(id, ver, state)| VersionInfo {
            id: id.into(),
            version_string: ver.into(),
            state: state.into(),
            ..Default::default()
        }),
        builds: build
            .map(|(number, state)| {
                vec![BuildInfo {
                    id: format!("b-{number}"),
                    number: number.into(),
                    marketing_version: Some("1.5".into()),
                    processing_state: state.into(),
                    ..Default::default()
                }]
            })
            .unwrap_or_default(),
        ..Default::default()
    }
}

#[test]
fn first_snapshot_is_silent() {
    let next = snap(Some(("v", "1.5", "IN_REVIEW")), Some(("42", "VALID")));
    assert!(notices(None, &next).is_empty());
}

#[test]
fn unchanged_is_silent() {
    let s = snap(Some(("v", "1.5", "IN_REVIEW")), Some(("42", "VALID")));
    assert!(notices(Some(&s), &s.clone()).is_empty());
}

#[test]
fn version_moves_into_review() {
    let prev = snap(Some(("v", "1.5", "WAITING_FOR_REVIEW")), None);
    let next = snap(Some(("v", "1.5", "IN_REVIEW")), None);
    let n = notices(Some(&prev), &next);
    assert_eq!(n.len(), 1);
    assert_eq!(n[0].title, "App Store · NotesApp 1.5 is In Review");
    assert_eq!(n[0].body, "It was Waiting for Review.");
}

#[test]
fn approval_says_to_bump_marketing_version() {
    let prev = snap(Some(("v", "1.5", "IN_REVIEW")), None);
    let next = snap(Some(("v", "1.5", "PENDING_DEVELOPER_RELEASE")), None);
    let n = notices(Some(&prev), &next);
    assert_eq!(n[0].title, "App Store · NotesApp 1.5 is Pending Developer Release");
    assert_eq!(n[0].body, "Apple approved it. Next build should bump MARKETING_VERSION to 1.6.");

    // Released afterwards: still a change, but approval is not repeated.
    let live = snap(Some(("v", "1.5", "READY_FOR_DISTRIBUTION")), None);
    let n = notices(Some(&next), &live);
    assert_eq!(n[0].title, "App Store · NotesApp 1.5 is Ready for Distribution");
    assert_eq!(n[0].body, "It was Pending Developer Release.");
}

#[test]
fn rejection_points_to_resolution_center() {
    let prev = snap(Some(("v", "1.5", "IN_REVIEW")), None);
    let next = snap(Some(("v", "1.5", "REJECTED")), None);
    let n = notices(Some(&prev), &next);
    assert_eq!(n[0].title, "App Store · NotesApp 1.5 is Rejected");
    assert!(n[0].body.contains("Resolution Center"));
}

#[test]
fn new_version_in_prepare_is_silent_but_submitted_is_not() {
    let prev = snap(Some(("v1", "1.4", "READY_FOR_DISTRIBUTION")), None);
    assert!(notices(Some(&prev), &snap(Some(("v2", "1.5", "PREPARE_FOR_SUBMISSION")), None)).is_empty());
    let n = notices(Some(&prev), &snap(Some(("v2", "1.5", "WAITING_FOR_REVIEW")), None));
    assert_eq!(n[0].title, "App Store · NotesApp 1.5 is Waiting for Review");
}

#[test]
fn build_processing_outcomes() {
    let prev = snap(None, Some(("42", "PROCESSING")));
    let done = notices(Some(&prev), &snap(None, Some(("42", "VALID"))));
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].title, "App Store · NotesApp build 42 (1.5) is Ready");

    let failed = notices(Some(&prev), &snap(None, Some(("42", "FAILED"))));
    assert_eq!(failed[0].title, "App Store · NotesApp build 42 (1.5) is Processing Failed");

    // Still processing, or a new upload that is processing: nothing yet.
    assert!(notices(Some(&prev), &snap(None, Some(("43", "PROCESSING")))).is_empty());
    // A new build already processed between two checks is announced.
    let n = notices(Some(&snap(None, Some(("42", "VALID")))), &snap(None, Some(("43", "VALID"))));
    assert_eq!(n[0].title, "App Store · NotesApp build 43 (1.5) is Ready");
}
