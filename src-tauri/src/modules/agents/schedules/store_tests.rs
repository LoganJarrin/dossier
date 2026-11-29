use rusqlite::Connection;

use super::engine::next_wake;
use super::model::{ScheduleInput, Target, OUTCOME_SKIPPED, OUTCOME_STARTED};
use super::spec::ScheduleSpec;
use super::{service, store};
use crate::core::error::AppResult;
use crate::modules::agents::inbox::{self, Kind};
use crate::modules::agents::routing::ModelChoice;
use crate::modules::agents::testkit;

fn input(repo_id: i64) -> ScheduleInput {
    ScheduleInput {
        id: None,
        name: "  Morning triage ".into(),
        repo_id,
        prompt: "Look at yesterday's issues".into(),
        spec: ScheduleSpec::Weekdays { at: 9 * 60 },
        target: Target::Continue,
        model: ModelChoice::Opus,
        permission_mode: "acceptEdits".into(),
        effort: Some("default".into()),
        enabled: true,
    }
}

fn standing_rows(c: &Connection) -> AppResult<i64> {
    Ok(c.query_row("SELECT COUNT(*) FROM agents_standing_threads WHERE kind = 'schedule'", [], |r| r.get(0))?)
}

#[test]
fn validation_tidies_and_rejects() {
    let ok = service::validate(input(1)).unwrap();
    assert_eq!(ok.name, "Morning triage");
    assert_eq!(ok.effort, None, "\"default\" means the CLI default");
    assert!(service::validate(ScheduleInput { name: "   ".into(), ..input(1) }).is_err());
    assert!(service::validate(ScheduleInput { prompt: " ".into(), ..input(1) }).is_err());
    assert!(service::validate(ScheduleInput { permission_mode: "yolo".into(), ..input(1) }).is_err());
    assert!(service::validate(ScheduleInput { effort: Some("huge".into()), ..input(1) }).is_err());
    assert!(service::validate(ScheduleInput { spec: ScheduleSpec::EveryHours { hours: 0 }, ..input(1) }).is_err());
    assert!(service::validate(ScheduleInput { name: "x".repeat(81), ..input(1) }).is_err());
}

#[test]
fn save_list_and_outcomes() {
    let c = crate::modules::test_conn();
    let repo = testkit::repo(&c, "notes", None).unwrap();
    testkit::Thread { id: "t9", repo_id: repo, title: "Morning triage", ..Default::default() }.insert(&c).unwrap();
    let id = store::save(&c, &service::validate(input(repo)).unwrap(), Some("2026-11-30T14:00:00Z")).unwrap();
    let v = &store::list(&c).unwrap()[0];
    assert_eq!((v.id, v.repo_name.as_str(), v.spec, v.target), (id, "notes", ScheduleSpec::Weekdays { at: 540 }, Target::Continue));
    assert_eq!(v.next_run_at.as_deref(), Some("2026-11-30T14:00:00Z"));

    store::record(&c, id, &store::Outcome { outcome: OUTCOME_STARTED, note: Some("Started"), thread_id: Some("t9"), ran: true }).unwrap();
    store::set_pending(&c, id, Some("2026-11-30T14:00:00Z"), Some("2026-11-30T14:15:00Z")).unwrap();
    let s = store::get(&c, id).unwrap();
    assert_eq!(s.view.last_thread_title.as_deref(), Some("Morning triage"));
    assert!(s.view.last_run_at.is_some());
    assert_eq!(s.retry_at.as_deref(), Some("2026-11-30T14:15:00Z"));

    // A skip keeps the last run time and thread.
    store::record(&c, id, &store::Outcome { outcome: OUTCOME_SKIPPED, note: Some("Skipped"), thread_id: None, ran: false }).unwrap();
    let s = store::get(&c, id).unwrap();
    assert_eq!((s.view.last_outcome.as_deref(), s.view.last_thread_id.as_deref()), (Some("skipped"), Some("t9")));

    // The earliest of due time and retry wakes the engine; disabled ones don't.
    let rows = store::rows(&c).unwrap();
    assert_eq!(next_wake(&rows).map(crate::core::time::fmt_utc).as_deref(), Some("2026-11-30T14:00:00Z"));
    store::set_enabled(&c, id, false, None).unwrap();
    assert_eq!(next_wake(&store::rows(&c).unwrap()), None);
    assert_eq!(store::get(&c, id).unwrap().view.pending_due_at, None, "disabling drops a deferred run");

    // Edits keep the id and replace the spec.
    let edit = ScheduleInput { id: Some(id), spec: ScheduleSpec::EveryHours { hours: 6 }, target: Target::NewThread, ..service::validate(input(repo)).unwrap() };
    store::save(&c, &edit, None).unwrap();
    assert_eq!(store::get(&c, id).unwrap().view.spec, ScheduleSpec::EveryHours { hours: 6 });
    assert!(store::save(&c, &ScheduleInput { id: Some(999), ..edit }, None).is_err());
}

#[test]
fn a_continuing_thread_is_standing_until_the_schedule_goes() {
    let c = crate::modules::test_conn();
    let repo = testkit::repo(&c, "r", None).unwrap();
    testkit::Thread { id: "t1", repo_id: repo, ..Default::default() }.insert(&c).unwrap();
    let id = store::save(&c, &service::validate(input(repo)).unwrap(), None).unwrap();
    c.execute("INSERT INTO agents_standing_threads(kind, owner_id, repo_id, thread_id) VALUES ('schedule', ?1, ?2, 't1')", rusqlite::params![id, repo]).unwrap();
    assert_eq!(inbox::standing(&c, Kind::Schedule, id, repo).unwrap().map(|r| r.thread_id).as_deref(), Some("t1"));
    let standing: bool = c
        .query_row(&format!("SELECT {} FROM agents_threads t WHERE t.id = 't1'", inbox::is_standing_sql("t")), [], |r| r.get(0))
        .unwrap();
    assert!(standing, "settle and cleanup skip it");
    inbox::forget(&c, Kind::Schedule, id).unwrap();
    store::delete(&c, id).unwrap();
    assert_eq!(standing_rows(&c).unwrap(), 0);
    assert!(store::list(&c).unwrap().is_empty());
}

#[tokio::test]
async fn service_delete_forgets_the_standing_thread() {
    let db = crate::modules::test_db();
    let id = db
        .with(|c| {
            let repo = testkit::repo(c, "r", None)?;
            testkit::Thread { id: "t1", repo_id: repo, ..Default::default() }.insert(c)?;
            let id = store::save(c, &service::validate(input(repo)).unwrap(), None)?;
            c.execute("INSERT INTO agents_standing_threads(kind, owner_id, repo_id, thread_id) VALUES ('schedule', ?1, ?2, 't1')", rusqlite::params![id, repo])?;
            Ok(id)
        })
        .unwrap();
    // Switching to a new thread per run releases the old continuing thread.
    let mut edit = service::validate(input(1)).unwrap();
    edit.id = Some(id);
    edit.target = Target::NewThread;
    let v = service::save(&db, edit).await.unwrap();
    assert!(v.next_run_at.is_some(), "enabled schedules get a next run");
    assert_eq!(db.with(|c| standing_rows(c)).unwrap(), 0);
    service::delete(&db, id).await.unwrap();
    assert!(service::list(&db).await.unwrap().is_empty());
}
