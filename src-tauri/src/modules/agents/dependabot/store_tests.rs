use super::*;
use crate::core::db::Db;
use crate::modules::agents::dependabot::model::{DepPr, RepoReport};

fn db() -> Db {
    crate::modules::test_db()
}

fn summary(prs: usize) -> RunSummary {
    let pr = |n: i64| DepPr {
        number: n,
        title: "Bump".into(),
        url: String::new(),
        created_at: String::new(),
        mergeable: "unknown".into(),
        checks: "none".into(),
        branch: String::new(),
    };
    RunSummary {
        repos_checked: 3,
        repos: vec![RepoReport { repo: "o/r".into(), prs: (0..prs as i64).map(pr).collect(), ..Default::default() }],
        alerts_off: vec!["o/quiet".into()],
    }
}

fn run<'a>(at: &'a str, status: &'a str, s: &'a RunSummary) -> NewRun<'a> {
    NewRun { started_at: at, finished_at: at, status, trigger: "schedule", error: None, summary: s }
}

#[test]
fn runs_round_trip_and_schedule_marks() {
    db().with(|c| {
        assert_eq!(schedule_marks(c)?, (None, None));
        let s = summary(2);
        insert_run(c, &run("2026-10-01T10:00:00.000Z", "failed", &s))?;
        assert_eq!(schedule_marks(c)?, (None, Some("2026-10-01T10:00:00.000Z".into())));
        insert_run(c, &run("2026-10-02T10:00:00.000Z", "ok", &s))?;
        insert_run(c, &run("2026-10-03T10:00:00.000Z", "network", &s))?;
        // Failures before the last success no longer hold the schedule.
        assert_eq!(schedule_marks(c)?, (Some("2026-10-02T10:00:00.000Z".into()), None));
        let ok = latest_run(c, Some("ok"))?.unwrap();
        assert_eq!((ok.prs, ok.alerts), (2, 0));
        assert_eq!(ok.summary, s);
        assert_eq!(latest_run(c, None)?.unwrap().status, "network");
        Ok(())
    })
    .unwrap();
}

#[test]
fn old_runs_are_pruned() {
    db().with(|c| {
        let s = summary(0);
        for i in 0..(KEEP_RUNS + 5) {
            insert_run(c, &run(&format!("2026-10-01T10:00:{:02}.000Z", i % 60), "ok", &s))?;
        }
        let n: i64 = c.query_row("SELECT COUNT(*) FROM agents_dependabot_runs", [], |r| r.get(0))?;
        assert_eq!(n, KEEP_RUNS);
        Ok(())
    })
    .unwrap();
}

#[test]
fn dossier_repos_are_the_enabled_ones() {
    db().with(|c| {
        c.execute("INSERT INTO agents_repos(name, path, remote) VALUES ('notes-app', '/r', 'acme-labs/notes-app')", [])?;
        c.execute("INSERT INTO agents_repos(name, path, enabled) VALUES ('off', '/o', 0)", [])?;
        assert_eq!(dossier_repos(c)?.len(), 1);
        Ok(())
    })
    .unwrap();
}
