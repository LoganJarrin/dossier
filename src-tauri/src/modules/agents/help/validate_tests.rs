use super::*;
use serde_json::json;

const SLUG: &str = "acme-labs/notes-app";

#[test]
fn actions_and_text_are_checked() {
    let r = parse_args(&json!({"action": "push_branch", "reason": "  Need a preview \u{7}build "}), Some(SLUG)).unwrap();
    assert_eq!(r.action, Action::PushBranch);
    assert_eq!(r.reason, "Need a preview build");
    assert_eq!(r.details, "");
    assert_eq!(r.params, json!({}));
    assert!(parse_args(&json!({"action": "rm -rf", "reason": "x"}), Some(SLUG)).is_err());
    assert!(parse_args(&json!({"action": "manual", "reason": "   "}), Some(SLUG)).is_err());
    assert!(parse_args(&json!({"action": "manual"}), None).is_err());
    let long = "x".repeat(MAX_REASON + 1);
    assert!(parse_args(&json!({"action": "question", "reason": long}), None).is_err());
    let details = "y".repeat(MAX_DETAILS + 1);
    assert!(parse_args(&json!({"action": "question", "reason": "q", "details": details}), None).is_err());
    let ok = parse_args(&json!({"action": "local_preview", "reason": "see it", "details": "line\nline"}), None).unwrap();
    assert_eq!(ok.details, "line\nline");
}

#[test]
fn github_read_needs_one_target() {
    let read = |v| parse_args(&v, Some(SLUG));
    let r = read(json!({"action": "github_read", "reason": "ci", "run_id": 123456})).unwrap();
    assert_eq!(r.params, json!({"run_id": 123456}));
    let r = read(json!({"action": "github_read", "reason": "ci", "run_id": "987"})).unwrap();
    assert_eq!(r.params, json!({"run_id": 987}));
    assert!(read(json!({"action": "github_read", "reason": "ci"})).is_err());
    assert!(read(json!({"action": "github_read", "reason": "ci", "run_id": -1})).is_err());
    assert!(read(json!({"action": "github_read", "reason": "ci", "run_id": "1; rm"})).is_err());
    assert!(read(json!({"action": "github_read", "reason": "ci", "run_id": 1, "api_path": "repos/acme-labs/notes-app/pulls"})).is_err());
    assert!(parse_args(&json!({"action": "github_read", "reason": "ci", "run_id": 1}), None).is_err());
}

#[test]
fn api_paths_are_allowlisted() {
    let ok = |p: &str| check_api_path(p, SLUG).unwrap_or_else(|e| panic!("{p}: {e}"));
    assert_eq!(ok("repos/acme-labs/notes-app/actions/runs"), "repos/acme-labs/notes-app/actions/runs");
    assert_eq!(ok("/repos/ACME-LABS/NOTES-APP/pulls/12"), "repos/acme-labs/notes-app/pulls/12");
    assert_eq!(
        ok("repos/acme-labs/notes-app/actions/runs?branch=dossier/x-1&per_page=5"),
        "repos/acme-labs/notes-app/actions/runs?branch=dossier/x-1&per_page=5"
    );
    ok("repos/acme-labs/notes-app/commits/abc123/check-runs");
    ok("repos/acme-labs/notes-app/contents/package.json");
    let no = |p: &str| assert!(check_api_path(p, SLUG).is_err(), "{p}");
    no("repos/other/repo/pulls");
    no("repos/acme-labs/notes-app");
    no("repos/acme-labs/notes-app/");
    no("repos/acme-labs/notes-app/hooks");
    no("repos/acme-labs/notes-app/actions/secrets");
    no("repos/acme-labs/notes-app/pulls/../../other");
    no("repos/acme-labs/notes-app//pulls");
    no("repos/acme-labs/notes-app/pulls --method POST");
    no("repos/acme-labs/notes-app/pulls?state=open;rm");
    no("repos/acme-labs/notes-app/pulls?State=open");
    no("repos/acme-labs/notes-app/pulls?");
    no("repos/acme-labs/notes-app/pulls%2F..");
    no("-X POST repos/acme-labs/notes-app/pulls");
    no("https://api.github.com/repos/acme-labs/notes-app/pulls");
    no("repos/acme-labs/notes-app/pullsx");
    no(&format!("repos/acme-labs/notes-app/contents/{}", "a".repeat(MAX_API_PATH)));
}
