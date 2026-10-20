use super::*;

#[test]
fn labels_both_vocabularies() {
    assert_eq!(version_label("PREPARE_FOR_SUBMISSION"), "Prepare for Submission");
    assert_eq!(version_label("WAITING_FOR_REVIEW"), "Waiting for Review");
    assert_eq!(version_label("IN_REVIEW"), "In Review");
    assert_eq!(version_label("PENDING_DEVELOPER_RELEASE"), "Pending Developer Release");
    assert_eq!(version_label("READY_FOR_SALE"), "Ready for Distribution");
    assert_eq!(version_label("READY_FOR_DISTRIBUTION"), "Ready for Distribution");
    assert_eq!(version_label("REJECTED"), "Rejected");
    assert_eq!(version_label("DEVELOPER_REJECTED"), "Developer Rejected");
    assert_eq!(version_label("METADATA_REJECTED"), "Metadata Rejected");
}

#[test]
fn unknown_codes_become_title_case() {
    assert_eq!(version_label("SOMETHING_APPLE_ADDED"), "Something Apple Added");
    assert_eq!(title_case("in__review"), "In Review");
    assert_eq!(title_case(""), "");
}

#[test]
fn approval_rejection_and_tones() {
    assert!(is_approved("PENDING_DEVELOPER_RELEASE"));
    assert!(is_approved("READY_FOR_DISTRIBUTION"));
    assert!(is_approved("READY_FOR_SALE"));
    assert!(!is_approved("IN_REVIEW"));
    assert!(!is_approved("REJECTED"));
    assert!(is_rejected("METADATA_REJECTED"));
    assert!(!is_rejected("DEVELOPER_REJECTED"));
    assert!(is_live("READY_FOR_SALE"));
    assert!(!is_live("PENDING_DEVELOPER_RELEASE"));

    assert_eq!(version_tone("IN_REVIEW"), Tone::Running);
    assert_eq!(version_tone("WAITING_FOR_REVIEW"), Tone::Running);
    assert_eq!(version_tone("PREPARE_FOR_SUBMISSION"), Tone::Needs);
    assert_eq!(version_tone("PENDING_DEVELOPER_RELEASE"), Tone::Needs);
    assert_eq!(version_tone("READY_FOR_DISTRIBUTION"), Tone::Done);
    assert_eq!(version_tone("REJECTED"), Tone::Failed);
    assert_eq!(version_tone("REPLACED_WITH_NEW_VERSION"), Tone::Muted);
}

#[test]
fn build_labels() {
    assert_eq!(build_label("42", "PROCESSING", false), "Build 42 · Processing");
    assert_eq!(build_label("42", "VALID", false), "Build 42 · Ready");
    assert_eq!(build_label("42", "VALID", true), "Build 42 · Expired");
    assert_eq!(build_state_label("FAILED", false), "Processing Failed");
    assert_eq!(build_tone("PROCESSING", false), Tone::Running);
    assert_eq!(build_tone("VALID", false), Tone::Done);
    assert_eq!(build_tone("INVALID", false), Tone::Failed);
    assert_eq!(build_tone("VALID", true), Tone::Muted);
}

#[test]
fn next_minor_versions() {
    assert_eq!(next_minor("1.5").as_deref(), Some("1.6"));
    assert_eq!(next_minor("1.5.2").as_deref(), Some("1.6.0"));
    assert_eq!(next_minor("1.9").as_deref(), Some("1.10"));
    assert_eq!(next_minor("2").as_deref(), Some("2.1"));
    assert_eq!(next_minor(" 3.0 ").as_deref(), Some("3.1"));
    assert_eq!(next_minor("1.5b"), None);
    assert_eq!(next_minor(""), None);
    assert_eq!(next_minor("1..2"), None);
}
