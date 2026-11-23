use super::*;
use crate::modules::agents::testkit;

#[test]
fn the_migration_keeps_every_sources_thread() {
    let db = crate::modules::test_db();
    db.with(|c| {
        testkit::repo(c, "r", None)?;
        testkit::Thread { id: "m", ..Default::default() }.insert(c)?;
        testkit::Thread { id: "ci", ..Default::default() }.insert(c)?;
        testkit::Thread { id: "dep", ..Default::default() }.insert(c)?;
        c.execute(
            "INSERT INTO agents_mail_rules(id, name, thread_title) VALUES (7, 'Sentry', 'Sentry Errors')",
            [],
        )?;
        c.execute("INSERT INTO agents_mail_rule_threads(rule_id, repo_id, thread_id) VALUES (7, 1, 'm')", [])?;
        c.execute("INSERT INTO agents_ci_repos(repo_id, thread_id, baseline_at) VALUES (1, 'ci', '2026-10-01T00:00:00.000Z')", [])?;
        c.execute(
            "INSERT INTO agents_dependabot_threads(repo_id, thread_id, last_fingerprint, last_sent_at) VALUES (1, 'dep', 'pr1', '2026-10-02T00:00:00.000Z')",
            [],
        )?;
        c.execute_batch("DROP TABLE agents_standing_threads;")?;
        c.execute_batch(STANDING_THREADS_018)?;
        assert_eq!(standing(c, Kind::Mail, 7, 1)?.map(|r| r.thread_id).as_deref(), Some("m"));
        assert_eq!(standing(c, Kind::Ci, 0, 1)?.map(|r| r.thread_id).as_deref(), Some("ci"));
        let dep = standing(c, Kind::Dependabot, 0, 1)?.unwrap();
        assert_eq!((dep.thread_id.as_str(), dep.last_fingerprint.as_deref()), ("dep", Some("pr1")));
        assert_eq!(threads_of(c, Kind::Mail, 7)?.len(), 1);
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_standing_thread_serves_until_archived_or_gone() {
    let db = crate::modules::test_db();
    db.with(|c| {
        testkit::repo_and_thread(c)?;
        assert_eq!(standing(c, Kind::Ci, 0, 1)?, None);
        standing::record(c, Kind::Ci, 0, 1, "t1", Some("fp"))?;
        let row = standing(c, Kind::Ci, 0, 1)?.unwrap();
        assert_eq!((row.thread_id.as_str(), row.last_fingerprint.as_deref()), ("t1", Some("fp")));
        assert!(row.last_sent_at.is_some());
        assert_eq!(standing(c, Kind::Dependabot, 0, 1)?, None, "each source keeps its own");
        c.execute("UPDATE agents_threads SET archived = 1 WHERE id = 't1'", [])?;
        assert_eq!(standing(c, Kind::Ci, 0, 1)?, None);
        standing::record(c, Kind::Ci, 0, 1, "missing", None)?;
        assert_eq!(standing(c, Kind::Ci, 0, 1)?, None);
        standing::record(c, Kind::Mail, 3, 1, "t1", None)?;
        forget(c, Kind::Mail, 3)?;
        assert!(threads_of(c, Kind::Mail, 3)?.is_empty());
        Ok(())
    })
    .unwrap();
}
