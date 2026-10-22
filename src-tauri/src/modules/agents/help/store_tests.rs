use super::*;
use crate::core::db::Db;
use crate::modules::agents::help::model::{Action, Status};
use serde_json::json;

fn db() -> Db {
    let db = crate::modules::test_db();
    db.with(|c| {
        c.execute("INSERT INTO agents_repos(name, path, remote) VALUES ('notes-app', '/r', 'o/notes-app')", [])?;
        for id in ["t1", "t2"] {
            crate::modules::agents::testkit::Thread { id, title: "Deploy", branch: "dossier/deploy-a1", worktree: "/w", model: "auto", permission_mode: "auto", state: "done", ..Default::default() }.insert(c)?;
        }
        Ok(())
    })
    .unwrap();
    db
}

fn req(action: Action, reason: &str) -> NewRequest {
    NewRequest { action, reason: reason.into(), details: String::new(), params: json!({}) }
}

#[test]
fn insert_merges_duplicates_and_limits_per_thread() {
    db().with(|c| {
        let Inserted::New(a) = insert(c, "t1", 7, &req(Action::PushBranch, "preview"), false)? else { panic!() };
        assert_eq!(insert(c, "t1", 7, &req(Action::PushBranch, "again"), false)?, Inserted::Merged(a));
        assert!(matches!(insert(c, "t2", 8, &req(Action::PushBranch, "preview"), false)?, Inserted::New(_)), "other threads are separate");
        for i in 0..4 {
            assert!(matches!(insert(c, "t1", 7, &req(Action::Question, &format!("q{i}")), false)?, Inserted::New(_)));
        }
        assert!(matches!(insert(c, "t1", 7, &req(Action::Question, "q9"), false)?, Inserted::Limited(_)));
        let r = get(c, a)?;
        assert_eq!((r.action, r.status, r.thread_title.as_str(), r.repo_name.as_str(), r.run_id), (Action::PushBranch, Status::Pending, "Deploy", "notes-app", Some(7)));
        assert_eq!(pending_count(c)?, 6);
        assert_eq!(list_for_thread(c, "t1")?.len(), 5);
        Ok(())
    })
    .unwrap();
}

#[test]
fn hourly_limit_counts_every_thread() {
    db().with(|c| {
        for i in 0..policy::MAX_PER_HOUR {
            let t = if i % 2 == 0 { "t1" } else { "t2" };
            let r = req(Action::Question, &format!("q{i}"));
            let Inserted::New(id) = insert(c, t, 1, &r, false)? else { panic!("{i}") };
            transition(c, id, Status::Pending, Status::Answered, Some("ok"))?;
        }
        assert!(matches!(insert(c, "t1", 1, &req(Action::Manual, "x"), false)?, Inserted::Limited(_)));
        Ok(())
    })
    .unwrap();
}

#[test]
fn transitions_are_guarded_and_delivery_tracked() {
    db().with(|c| {
        let Inserted::New(id) = insert(c, "t1", 1, &req(Action::OpenPr, "pr"), false)? else { panic!() };
        assert!(!transition(c, id, Status::Approved, Status::Running, None)?);
        assert!(transition(c, id, Status::Pending, Status::Approved, None)?);
        assert!(get(c, id)?.decided_at.is_some());
        assert!(transition(c, id, Status::Approved, Status::Running, None)?);
        assert!(undelivered(c)?.is_empty());
        assert!(finish(c, id, true, "Opened #4")?);
        assert!(!finish(c, id, false, "again")?);
        let r = get(c, id)?;
        assert_eq!((r.status, r.result.as_deref()), (Status::Done, Some("Opened #4")));
        assert_eq!(undelivered(c)?, vec![id]);
        mark_delivered(c, id)?;
        assert!(undelivered(c)?.is_empty());
        Ok(())
    })
    .unwrap();
}

#[test]
fn auto_approved_requests_start_approved_and_recover() {
    db().with(|c| {
        let Inserted::New(a) = insert(c, "t1", 1, &req(Action::PushBranch, "p"), true)? else { panic!() };
        let Inserted::New(b) = insert(c, "t1", 1, &req(Action::LocalPreview, "l"), true)? else { panic!() };
        let r = get(c, a)?;
        assert!(r.auto_approved && r.status == Status::Approved);
        assert!(transition(c, b, Status::Approved, Status::Running, None)?);
        assert_eq!(recover(c)?, vec![a]);
        assert_eq!(get(c, b)?.status, Status::Failed);
        let Inserted::New(q) = insert(c, "t2", 1, &req(Action::Question, "q"), false)? else { panic!() };
        let Inserted::New(a) = insert(c, "t2", 1, &req(Action::Question, "approved one"), false)? else { panic!() };
        assert!(transition(c, a, Status::Pending, Status::Approved, None)?);
        assert_eq!(decline_for_thread(c, "t2", "archived")?, 2, "approved but not started is declined too");
        assert_eq!(get(c, q)?.status, Status::Declined);
        assert_eq!(get(c, a)?.status, Status::Declined);
        assert!(!transition(c, a, Status::Approved, Status::Running, None)?, "a declined request never runs");
        assert!(!undelivered(c)?.contains(&q));
        Ok(())
    })
    .unwrap();
}
