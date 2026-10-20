use super::*;
use serde_json::json;

#[test]
fn owners_and_slugs_are_validated() {
    assert!(valid_owner("octo-dev"));
    assert!(valid_owner("acme-labs"));
    assert!(!valid_owner("-x"));
    assert!(!valid_owner("a b"));
    assert!(!valid_owner(""));
    assert!(valid_slug("acme-labs/notes-app"));
    assert!(valid_slug("octo-dev/dossier.v2"));
    assert!(!valid_slug("octo-dev"));
    assert!(!valid_slug("a/b/c"));
    assert!(!valid_slug("a/../b"));
    assert!(!valid_slug("x/y?state=closed"));
    assert!(!valid_slug("x/.hidden"));
}

#[test]
fn orgs_skip_noise() {
    assert_eq!(parse_orgs("acme-labs\n\nShowing 1 of 1 organization\n"), vec!["acme-labs"]);
}

#[test]
fn repo_list_skips_archived_forks_and_bad_names() {
    let out = json!([
        { "nameWithOwner": "octo-dev/dossier", "isArchived": false, "isFork": false },
        { "nameWithOwner": "octo-dev/old", "isArchived": true, "isFork": false },
        { "nameWithOwner": "octo-dev/fork", "isArchived": false, "isFork": true },
        { "nameWithOwner": "octo-dev/bad name", "isArchived": false, "isFork": false }
    ])
    .to_string();
    assert_eq!(parse_repo_list(&out).unwrap(), vec!["octo-dev/dossier"]);
    assert!(parse_repo_list("not json").is_err());
}

#[test]
fn check_rollups() {
    assert_eq!(checks_state(&[]), "none");
    let ok = json!({ "status": "COMPLETED", "conclusion": "SUCCESS" });
    let skipped = json!({ "status": "COMPLETED", "conclusion": "SKIPPED" });
    let running = json!({ "status": "IN_PROGRESS", "conclusion": "" });
    let failed = json!({ "status": "COMPLETED", "conclusion": "FAILURE" });
    let ctx_pending = json!({ "state": "PENDING" });
    let ctx_error = json!({ "state": "ERROR" });
    assert_eq!(checks_state(&[ok.clone(), skipped.clone()]), "passing");
    assert_eq!(checks_state(&[ok.clone(), running]), "pending");
    assert_eq!(checks_state(&[ok.clone(), ctx_pending]), "pending");
    assert_eq!(checks_state(&[ok.clone(), failed]), "failing");
    assert_eq!(checks_state(&[ok, ctx_error]), "failing");
}

#[test]
fn prs_are_read_and_titles_cleaned() {
    let out = json!([{
        "number": 41,
        "title": "Bump next\nfrom 15.1.0 to 15.2.3",
        "url": "https://github.com/o/r/pull/41",
        "createdAt": "2026-10-12T06:00:00Z",
        "mergeable": "CONFLICTING",
        "headRefName": "dependabot/npm_and_yarn/next-15.2.3",
        "statusCheckRollup": [{ "status": "COMPLETED", "conclusion": "SUCCESS" }]
    }])
    .to_string();
    let prs = parse_prs(&out).unwrap();
    assert_eq!(prs.len(), 1);
    assert_eq!(prs[0].title, "Bump next from 15.1.0 to 15.2.3");
    assert_eq!(prs[0].mergeable, "conflicting");
    assert_eq!(prs[0].checks, "passing");
    assert_eq!(prs[0].branch, "dependabot/npm_and_yarn/next-15.2.3");
}

#[test]
fn alerts_are_read() {
    let out = json!([{
        "number": 7,
        "state": "open",
        "html_url": "https://github.com/o/r/security/dependabot/7",
        "dependency": { "package": { "ecosystem": "npm", "name": "undici" }, "manifest_path": "pnpm-lock.yaml" },
        "security_advisory": { "ghsa_id": "GHSA-xxxx-yyyy-zzzz", "summary": "Undici: proxy auth leak", "severity": "high" },
        "security_vulnerability": { "first_patched_version": { "identifier": "6.21.1" } }
    }, { "number": 8, "state": "fixed" }])
    .to_string();
    let alerts = parse_alerts(&out).unwrap();
    assert_eq!(alerts.len(), 1);
    let a = &alerts[0];
    assert_eq!((a.number, a.severity.as_str(), a.package.as_str()), (7, "high", "undici"));
    assert_eq!(a.manifest, "pnpm-lock.yaml");
    assert_eq!(a.patched.as_deref(), Some("6.21.1"));
    assert_eq!(a.ghsa.as_deref(), Some("GHSA-xxxx-yyyy-zzzz"));
}

#[test]
fn unavailable_alerts_are_recognised() {
    assert_eq!(alerts_unavailable("gh: Dependabot alerts are disabled for this repository. (HTTP 403)"), Some("disabled"));
    assert_eq!(alerts_unavailable("gh: Not Found (HTTP 404)"), Some("disabled"));
    assert_eq!(alerts_unavailable("gh: Resource not accessible by integration (HTTP 403)"), Some("forbidden"));
    assert_eq!(alerts_unavailable("error connecting to api.github.com"), None);
}

#[test]
fn clean_caps_and_flattens() {
    assert_eq!(clean("a\tb\n\nc", 10), "a b c");
    assert_eq!(clean("abcdef", 3), "abc…");
}
