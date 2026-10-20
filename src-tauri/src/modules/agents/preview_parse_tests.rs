//! Tests for `preview_parse`.

use super::*;

const DEPLOYMENTS: &str = r#"[
  {"id": 11, "sha": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "ref": "dossier/x", "environment": "Production", "created_at": "2026-10-20T10:00:00Z", "creator": {"login": "vercel[bot]"}},
  {"id": 12, "sha": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "ref": "dossier/x", "environment": "Preview", "created_at": "2026-10-20T11:00:00Z", "creator": {"login": "vercel[bot]"}},
  {"id": 13, "sha": "cccccccccccccccccccccccccccccccccccccccc", "ref": "dossier/x", "environment": "staging", "created_at": "2026-10-20T12:00:00Z", "creator": {"login": "someone"}}
]"#;

#[test]
fn parses_and_picks_newest_vercel_preview() {
    let list = parse_deployments(DEPLOYMENTS).unwrap();
    assert_eq!(list.len(), 3);
    assert!(is_vercel(&list[0]) && is_vercel(&list[1]) && !is_vercel(&list[2]));
    assert_eq!(pick_preview(&list).unwrap().id, 12);
}

#[test]
fn falls_back_to_any_vercel_and_none() {
    let list = parse_deployments(r#"[{"id": 1, "environment": "Production", "creator": {"login": "vercel[bot]"}}]"#).unwrap();
    assert_eq!(pick_preview(&list).unwrap().id, 1);
    let other = parse_deployments(r#"[{"id": 2, "environment": "github-pages", "creator": null}]"#).unwrap();
    assert!(pick_preview(&other).is_none());
    assert!(parse_deployments("not json").is_none());
    assert!(parse_deployments("[]").unwrap().is_empty());
}

#[test]
fn monorepo_environment_names_count_as_vercel() {
    let d = Deployment { id: 1, environment: "Preview – portfolio-site".into(), ..Default::default() };
    assert!(is_vercel(&d));
}

#[test]
fn states_map() {
    let st = |s: &str| DeployStatus { state: s.into(), ..Default::default() };
    assert_eq!(state_of(None), PreviewState::Building);
    assert_eq!(state_of(Some(&st("success"))), PreviewState::Ready);
    assert_eq!(state_of(Some(&st("inactive"))), PreviewState::Ready);
    assert_eq!(state_of(Some(&st("failure"))), PreviewState::Failed);
    assert_eq!(state_of(Some(&st("error"))), PreviewState::Failed);
    assert_eq!(state_of(Some(&st("in_progress"))), PreviewState::Building);
    assert_eq!(state_of(Some(&st("queued"))), PreviewState::Building);
}

#[test]
fn newest_status_and_urls() {
    let json = r#"[{"state": "success", "environment_url": "https://site-git-dossier-x-team.vercel.app",
        "target_url": "https://vercel.com/team/site/AbC123", "log_url": null, "created_at": "2026-10-20T11:02:00Z"}]"#;
    let s = parse_newest_status(json).unwrap().unwrap();
    assert_eq!(preview_url(&s).as_deref(), Some("https://site-git-dossier-x-team.vercel.app"));
    assert_eq!(log_url(&s).as_deref(), Some("https://vercel.com/team/site/AbC123"));
    assert!(parse_newest_status("[]").unwrap().is_none());
    assert!(parse_newest_status("{").is_none());
}

#[test]
fn target_url_is_the_site_only_when_not_the_dashboard() {
    let s = DeployStatus { target_url: Some("https://my-site.vercel.app".into()), ..Default::default() };
    assert_eq!(preview_url(&s).as_deref(), Some("https://my-site.vercel.app"));
    assert!(log_url(&s).is_none());
}

#[test]
fn only_safe_https() {
    assert!(safe_https(Some("http://x.vercel.app")).is_none());
    assert!(safe_https(Some("javascript:alert(1)")).is_none());
    assert!(safe_https(Some("https://user@evil.com")).is_none());
    assert!(safe_https(Some("https://a b.com")).is_none());
    assert!(safe_https(Some("https://")).is_none());
    assert!(safe_https(None).is_none());
    assert_eq!(safe_https(Some(" https://ok.vercel.app/path?q=1 ")).as_deref(), Some("https://ok.vercel.app/path?q=1"));
}

#[test]
fn shas_and_paths() {
    assert!(is_sha("0123456789abcdef0123456789abcdef01234567"));
    assert!(!is_sha("0123456"));
    assert!(!is_sha("zz23456789abcdef0123456789abcdef01234567"));
    assert_eq!(deployments_path("o/r", Some("dossier/x"), 5), "repos/o/r/deployments?ref=dossier/x&per_page=5");
    assert_eq!(deployments_path("o/r", None, 10), "repos/o/r/deployments?per_page=10");
    assert_eq!(statuses_path("o/r", 42), "repos/o/r/deployments/42/statuses?per_page=1");
}
