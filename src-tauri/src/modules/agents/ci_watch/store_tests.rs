use super::*;
use crate::core::db::Db;
use crate::core::time::now_rfc3339;
use crate::modules::agents::ci_watch::model::RepoResult;

fn db() -> Db {
    let db = crate::modules::test_db();
    db.with(|c| {
        c.execute("INSERT INTO agents_repos(name, path, remote, default_branch) VALUES ('notes-ios', '/r', 'o/notes-ios', 'main')", [])?;
        crate::modules::agents::testkit::Thread { title: "CI", branch: "dossier/ci-a1b2", worktree: "/w", model: "auto", permission_mode: "auto", state: "done", ..Default::default() }.insert(c)?;
        Ok(())
    })
    .unwrap();
    db
}

fn seen<'a>(run_id: i64, outcome: &'a str, thread: Option<&'a str>) -> Seen<'a> {
    Seen { run_id, outcome, workflow: "CI", branch: "main", title: "fix: x", url: "https://github.com/o/r/actions/runs/1", thread_id: thread }
}

#[test]
fn setting_defaults_on() {
    db().with(|c| {
        assert!(enabled(c));
        crate::core::settings::put(c, ENABLED_KEY, &serde_json::json!(false))?;
        assert!(!enabled(c));
        Ok(())
    })
    .unwrap();
}

#[test]
fn repos_branches_and_baseline() {
    db().with(|c| {
        let list = repos(c)?;
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].default_branch, "main");
        assert!(thread_branches(c, 1)?.contains("dossier/ci-a1b2"));
        assert!(!has_baseline(c, 1)?);
        set_baseline(c, 1, "2026-10-20T10:00:00.000Z")?;
        assert!(has_baseline(c, 1)?);
        Ok(())
    })
    .unwrap();
}

#[test]
fn seen_runs_dedupe_and_list_sent() {
    db().with(|c| {
        let now = now_rfc3339();
        mark_seen(c, 1, &[seen(10, "sent", Some("t1")), seen(9, "covered", Some("t1")), seen(8, "baseline", None)], &now)?;
        mark_seen(c, 1, &[seen(10, "baseline", None)], &now)?;
        let ids = handled(c, 1)?;
        assert_eq!(ids.len(), 3);
        let sent = recent_sent(c)?;
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].run_id, 10);
        assert_eq!(sent[0].thread_title.as_deref(), Some("CI"));
        assert_eq!(sent[0].dossier_repo, "notes-ios");
        assert_eq!(prune_seen(c)?, 0);
        mark_seen(c, 1, &[seen(7, "sent", None)], "2000-01-01T00:00:00.000Z")?;
        assert_eq!(prune_seen(c)?, 1);
        Ok(())
    })
    .unwrap();
}

#[test]
fn checks_round_trip() {
    db().with(|c| {
        assert!(latest_check(c)?.is_none());
        let summary = CheckSummary { repos_checked: 1, repos: vec![RepoResult { slug: "o/notes-ios".into(), new_runs: 2, ..Default::default() }] };
        let check = NewCheck {
            started_at: "2026-10-20T10:00:00.000Z",
            finished_at: "2026-10-20T10:01:00.000Z",
            status: "ok",
            trigger: "manual",
            error: None,
            sent: 2,
            summary: &summary,
        };
        insert_check(c, &check)?;
        let got = latest_check(c)?.unwrap();
        assert_eq!(got.sent, 2);
        assert_eq!(got.summary, summary);
        Ok(())
    })
    .unwrap();
}
