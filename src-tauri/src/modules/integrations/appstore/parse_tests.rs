use serde_json::{json, Value};

use super::*;
use crate::modules::integrations::appstore::model::Tone;

fn apps_fixture() -> Value {
    json!({
      "data": [
        {"type": "apps", "id": "6478123456",
         "attributes": {"name": "NotesApp", "bundleId": "com.example.notes", "sku": "NOTES1"},
         "links": {"self": "https://api.appstoreconnect.apple.com/v1/apps/6478123456"}},
        {"type": "apps", "id": "1599000001",
         "attributes": {"name": "Alpha Tools", "bundleId": "com.example.alpha", "sku": "ALPHA"}},
        {"type": "apps", "id": "../evil", "attributes": {"name": "Bad id"}}
      ],
      "links": {"self": "https://api.appstoreconnect.apple.com/v1/apps?fields%5Bapps%5D=name,bundleId,sku"},
      "meta": {"paging": {"total": 3, "limit": 50}}
    })
}

fn versions_fixture() -> Value {
    json!({
      "data": [
        {"type": "appStoreVersions", "id": "v-old",
         "attributes": {"platform": "IOS", "versionString": "1.4", "appStoreState": "READY_FOR_SALE",
                        "appVersionState": "READY_FOR_DISTRIBUTION", "releaseType": "MANUAL",
                        "createdDate": "2026-08-01T10:00:00-07:00"}},
        {"type": "appStoreVersions", "id": "v-new",
         "attributes": {"platform": "IOS", "versionString": "1.5", "appStoreState": "WAITING_FOR_REVIEW",
                        "appVersionState": "IN_REVIEW", "releaseType": "AFTER_APPROVAL",
                        "createdDate": "2026-10-12T09:30:00-07:00"}},
        {"type": "appStoreVersions", "id": "v-older",
         "attributes": {"platform": "IOS", "versionString": "1.3", "appStoreState": "REPLACED_WITH_NEW_VERSION",
                        "createdDate": "2026-06-01T10:00:00Z"}}
      ]
    })
}

fn builds_fixture() -> Value {
    json!({
      "data": [
        {"type": "builds", "id": "b-41",
         "attributes": {"version": "41", "uploadedDate": "2026-10-11T18:00:00-07:00", "processingState": "VALID", "expired": false},
         "relationships": {"preReleaseVersion": {"data": {"type": "preReleaseVersions", "id": "pre-15"}}}},
        {"type": "builds", "id": "b-42",
         "attributes": {"version": "42", "uploadedDate": "2026-10-13T08:15:00-07:00", "processingState": "PROCESSING", "expired": false},
         "relationships": {"preReleaseVersion": {"data": {"type": "preReleaseVersions", "id": "pre-15"}}}},
        {"type": "builds", "id": "b-30",
         "attributes": {"version": "30", "uploadedDate": "2026-07-01T08:00:00Z", "processingState": "VALID", "expired": true}}
      ],
      "included": [
        {"type": "preReleaseVersions", "id": "pre-15", "attributes": {"version": "1.5", "platform": "IOS"}}
      ]
    })
}

#[test]
fn parses_apps_sorted_and_drops_bad_ids() {
    let apps = parse_apps(&apps_fixture());
    assert_eq!(apps.len(), 2);
    assert_eq!(apps[0].name, "Alpha Tools");
    assert_eq!(apps[1].name, "NotesApp");
    assert_eq!(apps[1].id, "6478123456");
    assert_eq!(apps[1].bundle_id, "com.example.notes");
    assert_eq!(apps[1].sku, "NOTES1");
}

#[test]
fn app_ids_are_numeric() {
    assert!(is_app_id("6478123456"));
    assert!(!is_app_id(""));
    assert!(!is_app_id("12/34"));
    assert!(!is_app_id("123456789012345678901"));
}

#[test]
fn versions_prefer_app_version_state_and_sort_newest_first() {
    let versions = parse_versions(&versions_fixture());
    assert_eq!(versions.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), ["v-new", "v-old", "v-older"]);
    assert_eq!(versions[0].state, "IN_REVIEW");
    assert_eq!(versions[0].version_string, "1.5");
    assert_eq!(versions[0].release_type.as_deref(), Some("AFTER_APPROVAL"));
    assert_eq!(versions[1].state, "READY_FOR_DISTRIBUTION");
    assert_eq!(versions[2].state, "REPLACED_WITH_NEW_VERSION", "falls back to appStoreState");
}

#[test]
fn builds_carry_marketing_version_and_sort_newest_first() {
    let builds = parse_builds(&builds_fixture());
    assert_eq!(builds.iter().map(|b| b.number.as_str()).collect::<Vec<_>>(), ["42", "41", "30"]);
    assert_eq!(builds[0].processing_state, "PROCESSING");
    assert_eq!(builds[0].marketing_version.as_deref(), Some("1.5"));
    assert_eq!(builds[2].marketing_version, None);
    assert!(builds[2].expired);
}

#[test]
fn snapshot_in_review_with_live_version() {
    let app = parse_apps(&apps_fixture()).remove(1);
    let snap = snapshot(app, parse_versions(&versions_fixture()), parse_builds(&builds_fixture()), "2026-10-13T16:00:00Z");
    assert_eq!(snap.version.as_ref().unwrap().version_string, "1.5");
    assert_eq!(snap.version_label.as_deref(), Some("In Review"));
    assert_eq!(snap.version_tone, Tone::Running);
    assert_eq!(snap.live_version.as_deref(), Some("1.4"));
    assert_eq!(snap.build_label.as_deref(), Some("Build 42 · Processing"));
    assert_eq!(snap.build_tone, Tone::Running);
    assert_eq!(snap.note, None);
    assert_eq!(snap.connect_url, "https://appstoreconnect.apple.com/apps/6478123456/distribution");
    assert_eq!(snap.checked_at, "2026-10-13T16:00:00Z");
}

#[test]
fn rejected_and_approved_notes() {
    let rejected = VersionInfo { id: "v".into(), version_string: "1.5".into(), state: "METADATA_REJECTED".into(), ..Default::default() };
    assert!(version_note(&rejected).unwrap().contains("Resolution Center"));
    let approved = VersionInfo { state: "PENDING_DEVELOPER_RELEASE".into(), ..rejected.clone() };
    assert_eq!(version_note(&approved).as_deref(), Some("Approved. Next build should bump MARKETING_VERSION to 1.6."));
    let waiting = VersionInfo { state: "WAITING_FOR_REVIEW".into(), ..rejected };
    assert_eq!(version_note(&waiting), None);
}

#[test]
fn empty_and_odd_replies_do_not_fail() {
    let app = AppInfo { id: "1".into(), name: "New".into(), ..Default::default() };
    let snap = snapshot(app, parse_versions(&json!({})), parse_builds(&json!({"data": null})), "t");
    assert!(snap.version.is_none());
    assert!(snap.builds.is_empty());
    assert_eq!(snap.version_tone, Tone::Muted);
    assert!(parse_apps(&json!({"errors": []})).is_empty());
    // A version with only the old field and no date still parses.
    let v = parse_versions(&json!({"data": [{"id": "x", "attributes": {"appStoreState": "IN_REVIEW"}}]}));
    assert_eq!(v[0].state, "IN_REVIEW");
}
