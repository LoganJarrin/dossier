use super::*;

use crate::modules::agents::checkpoints::tests::TempRepo;
use crate::modules::agents::checkpoints::{snapshot, Phase};
use crate::modules::agents::rewind_note;
use crate::modules::agents::testkit;

fn read(repo: &TempRepo, rel: &str) -> Option<String> {
    std::fs::read_to_string(repo.path().join(rel)).ok()
}

fn insert_run(c: &Connection, prompt: &str, state: &str, start: Option<&str>, end: Option<&str>) -> AppResult<i64> {
    c.execute(
        "INSERT INTO agents_runs(thread_id, prompt, state, result_text, start_sha, end_sha) VALUES ('t1', ?1, ?2, ?3, ?4, ?5)",
        params![prompt, state, format!("reply to {prompt}"), start, end],
    )?;
    Ok(c.last_insert_rowid())
}

/// A repo whose `.gitignore` ignores `*.log`, with `untracked-start.txt`
/// left untracked, and thread `t1` on its `main` branch.
fn setup(name: &str) -> (TempRepo, Db) {
    let repo = TempRepo::new(name, true);
    repo.write(".gitignore", "*.log\n");
    repo.git(&["add", ".gitignore"]);
    repo.git(&["commit", "-q", "-m", "ignore logs"]);
    repo.write("untracked-start.txt", "pre\n");
    let wt = repo.path().to_string_lossy().to_string();
    let db = crate::modules::test_db();
    db.with(|c| {
        testkit::repo(c, "r", None)?;
        testkit::Thread { worktree: &wt, branch: "main", ..Default::default() }.insert(c)?;
        Ok(())
    })
    .unwrap();
    (repo, db)
}

/// Run 1 ("first", no checkpoints), then run 2 with checkpoints around an
/// agent that edits, deletes, commits and leaves new and ignored files.
async fn two_runs(repo: &TempRepo, db: &Db) -> (i64, i64, String) {
    let first = db.with(|c| insert_run(c, "first", "done", None, None)).unwrap();
    let id = db.with(|c| insert_run(c, "second", "working", None, None)).unwrap();
    let start = snapshot(repo.path(), id, Phase::Start).await.unwrap();
    repo.write("a.txt", "agent edit\n");
    repo.write("committed.txt", "by the agent\n");
    repo.git(&["add", "committed.txt"]);
    repo.git(&["commit", "-q", "-m", "agent commit"]);
    repo.write("new.txt", "new\n");
    repo.write("newdir/b.txt", "new too\n");
    repo.write("debug.log", "ignored\n");
    repo.write(".dossier/attachments/x.png", "dossier's\n");
    repo.write("untracked-start.txt", "pre\nedited\n");
    let end = snapshot(repo.path(), id, Phase::End).await.unwrap();
    db.with(|c| {
        c.execute("UPDATE agents_runs SET state = 'done', start_sha = ?2, end_sha = ?3 WHERE id = ?1", params![id, start, end])?;
        Ok(())
    })
    .unwrap();
    (first, id, start)
}

fn input(run_id: i64, files: bool, force: bool) -> RewindInput {
    RewindInput { thread_id: "t1".into(), run_id, files, force }
}

#[tokio::test]
async fn files_go_back_to_the_start_checkpoint_and_undo_brings_them_back() {
    let (repo, db) = setup("rw-files");
    let (first, second, start) = two_runs(&repo, &db).await;
    let agent_head = repo.git(&["rev-parse", "HEAD"]);

    let (out, changed) = rewind(&db, input(second, true, false)).await.unwrap();
    assert!(out.done && out.warning.is_none(), "{out:?}");
    assert_eq!(changed.len(), 1);
    assert_eq!(read(&repo, "a.txt").as_deref(), Some("one\ntwo\n"));
    assert_eq!(read(&repo, "untracked-start.txt").as_deref(), Some("pre\n"));
    for gone in ["committed.txt", "new.txt", "newdir/b.txt"] {
        assert!(!repo.path().join(gone).exists(), "{gone} is removed");
    }
    assert_eq!(read(&repo, "debug.log").as_deref(), Some("ignored\n"), "ignored files stay");
    assert_eq!(read(&repo, ".dossier/attachments/x.png").as_deref(), Some("dossier's\n"), ".dossier stays");
    assert_eq!(repo.git(&["rev-parse", "HEAD"]), repo.git(&["rev-parse", &format!("{start}^")]), "the agent's commit is undone");
    assert_eq!(repo.git(&["symbolic-ref", "--short", "HEAD"]), "main");
    let status = repo.git(&["status", "--porcelain", "--untracked-files=all"]);
    assert!(status.contains("?? untracked-start.txt") && !status.contains("A "), "untracked at the start is untracked again: {status}");
    assert_eq!(repo.git(&["diff", "--name-only", &start, &commit_worktree(repo.path(), "check").await.unwrap()]), "", "the tree is the start checkpoint");

    let (undo_ref, thread) = db
        .with(move |c| {
            let row = lifecycle::latest_rewind(c, "t1")?.unwrap();
            assert_eq!(store::get_run(c, first)?.rewound_at, None);
            assert!(store::get_run(c, second)?.rewound_at.is_some());
            assert_eq!(undo_info(c, "t1")?.map(|i| (i.run_id, i.files)), Some((second, true)));
            Ok((row.undo_ref.unwrap(), store::get_thread(c, "t1")?))
        })
        .unwrap();
    assert!(thread.new_session_next, "the next run starts a fresh session");
    assert_eq!(repo.git(&["rev-parse", &format!("{undo_ref}^")]), agent_head, "the undo ref keeps the commits");

    let (out, _) = undo(&db, "t1".into(), false).await.unwrap();
    assert!(out.done, "{out:?}");
    assert_eq!(repo.git(&["rev-parse", "HEAD"]), agent_head);
    assert_eq!(read(&repo, "a.txt").as_deref(), Some("agent edit\n"));
    assert_eq!(read(&repo, "new.txt").as_deref(), Some("new\n"));
    assert_eq!(read(&repo, "untracked-start.txt").as_deref(), Some("pre\nedited\n"));
    assert!(repo.path().join("committed.txt").exists());
    assert_eq!(repo.git(&["for-each-ref", &thread_ref_prefix("t1")]), "", "the undo ref goes once used");
    db.with(move |c| {
        assert_eq!(store::get_run(c, second)?.rewound_at, None);
        assert!(!store::get_thread(c, "t1")?.new_session_next);
        assert_eq!(undo_info(c, "t1")?, None);
        Ok(())
    })
    .unwrap();
}

#[tokio::test]
async fn owner_changes_since_the_last_run_stop_the_rewind_until_forced() {
    let (repo, db) = setup("rw-owner");
    let (_, second, _) = two_runs(&repo, &db).await;
    repo.write("owner.txt", "mine\n");
    repo.write("a.txt", "owner edit\n");

    let (out, changed) = rewind(&db, input(second, true, false)).await.unwrap();
    assert!(!out.done && changed.is_empty());
    assert_eq!(out.changed_paths, vec!["a.txt", "owner.txt"]);
    assert!(!out.baseline_missing);
    assert_eq!(read(&repo, "owner.txt").as_deref(), Some("mine\n"), "nothing was touched");
    assert!(repo.path().join("committed.txt").exists());
    db.with(move |c| {
        assert_eq!(store::get_run(c, second)?.rewound_at, None);
        assert_eq!(lifecycle::latest_rewind(c, "t1")?, None);
        Ok(())
    })
    .unwrap();

    let (out, _) = rewind(&db, input(second, true, true)).await.unwrap();
    assert!(out.done);
    assert!(!repo.path().join("owner.txt").exists());
    assert_eq!(read(&repo, "a.txt").as_deref(), Some("one\ntwo\n"));
}

#[tokio::test]
async fn conversation_only_touches_no_files() {
    let (repo, db) = setup("rw-convo");
    let (first, second, _) = two_runs(&repo, &db).await;
    db.with(move |c| {
        c.execute("UPDATE agents_runs SET start_sha = NULL WHERE id = ?1", [second])?;
        Ok(())
    })
    .unwrap();
    let head = repo.git(&["rev-parse", "HEAD"]);
    let status = repo.git(&["status", "--porcelain", "--untracked-files=all"]);

    let (out, _) = rewind(&db, input(second, false, false)).await.unwrap();
    assert!(out.done);
    assert_eq!(repo.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(repo.git(&["status", "--porcelain", "--untracked-files=all"]), status);
    assert_eq!(repo.git(&["for-each-ref", "refs/dossier/rewind/"]), "", "no undo ref without file changes");
    db.with(move |c| {
        assert!(store::get_run(c, second)?.rewound_at.is_some());
        assert_eq!(undo_info(c, "t1")?.map(|i| i.files), Some(false));
        // The next run is told about run 1 only, once.
        let next = lifecycle::queue_run(c, "t1", "try again")?.run_id;
        assert!(store::get_run(c, next)?.new_session);
        let note = rewind_note::launch_note(c, next, false)?.expect("a note");
        assert!(note.contains("Owner: first") && note.contains("reply to first"), "{note}");
        assert!(!note.contains("second") && note.contains("were not changed"), "{note}");
        assert_eq!(rewind_note::launch_note(c, next, true)?, None, "a resumed session already has it");
        c.execute("UPDATE agents_runs SET state = 'failed' WHERE id = ?1", [next])?;
        let after = lifecycle::queue_run(c, "t1", "once more")?.run_id;
        assert!(!store::get_run(c, after)?.new_session);
        assert!(rewind_note::launch_note(c, after, false)?.is_some_and(|n| n.contains("Owner: first")), "the first one died before its session began");
        assert_eq!(undo_info(c, "t1")?, None, "a run queued since ends the undo");
        assert_eq!(rewind_note::launch_note(c, first, false)?, None);
        Ok(())
    })
    .unwrap();
    let err = rewind(&db, input(first, false, false)).await.unwrap_err();
    assert!(matches!(err, AppError::Conflict(_)), "the queued run blocks another rewind: {err}");
}

#[tokio::test]
async fn pushed_commits_stop_a_files_rewind_until_forced() {
    let (repo, db) = setup("rw-pushed");
    let bare = TempRepo(std::env::temp_dir().join(format!("dossier-ckpt-rw-pushed-remote-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&bare.0);
    std::fs::create_dir_all(&bare.0).unwrap();
    bare.git(&["init", "-q", "--bare"]);
    let remote = bare.0.to_string_lossy().to_string();
    repo.git(&["remote", "add", "origin", &remote]);
    let (_, second, start) = two_runs(&repo, &db).await;
    let pushed = repo.git(&["log", "-1", "--format=%h %s"]);
    assert!(pushed.ends_with("agent commit"));

    // Not pushed yet: only the owner's-edits check applies, and there are none.
    assert_eq!(pushed_commits(repo.path(), "main", &start).await.unwrap(), Vec::<String>::new());
    repo.git(&["push", "-q", "-u", "origin", "main"]);
    assert_eq!(pushed_commits(repo.path(), "main", &start).await.unwrap(), vec![pushed.clone()]);
    assert_eq!(pushed_commits(repo.path(), "HEAD", &start).await.unwrap(), Vec::<String>::new(), "detached: no remote branch to compare");

    let (out, changed) = rewind(&db, input(second, true, false)).await.unwrap();
    assert!(!out.done && changed.is_empty());
    assert_eq!(out.pushed_commits, vec![pushed]);
    assert!(out.changed_paths.is_empty(), "kept apart from the owner's edits");
    assert!(repo.path().join("committed.txt").exists(), "nothing was touched");

    let (out, _) = rewind(&db, input(second, true, true)).await.unwrap();
    assert!(out.done);
    assert!(!repo.path().join("committed.txt").exists());
    assert_eq!(repo.git(&["rev-parse", "HEAD"]), repo.git(&["rev-parse", &format!("{start}^")]));
}

#[tokio::test]
async fn dead_threads_lose_their_undo_refs() {
    let (repo, db) = setup("rw-sweep");
    let snap = commit_worktree(repo.path(), "x").await.unwrap();
    for t in ["t1", "gone", "merged"] {
        repo.git(&["update-ref", &format!("{}1", thread_ref_prefix(t)), &snap]);
    }
    db.with(|c| {
        testkit::Thread { id: "merged", worktree: "/wt/merged", ..Default::default() }.insert(c)?;
        c.execute("INSERT INTO agents_thread_merge(thread_id, pr_state) VALUES ('merged', 'merged')", [])?;
        Ok(())
    })
    .unwrap();
    assert_eq!(thread_of_ref("refs/dossier/rewind/t1/1"), Some("t1"));
    assert_eq!(thread_of_ref("refs/dossier/runs/1/start"), None);
    assert_eq!(sweep_repo(&db, repo.path()).await.unwrap(), 2);
    assert_eq!(repo.git(&["for-each-ref", "--format=%(refname)", "refs/dossier/rewind/"]), "refs/dossier/rewind/t1/1");
    let wt = repo.path().to_string_lossy().to_string();
    forget_worktree(&db, repo.path(), &wt).await;
    assert_eq!(repo.git(&["for-each-ref", "refs/dossier/rewind/"]), "");
}

#[test]
fn refusals_come_before_anything_changes() {
    let db = crate::modules::test_db();
    db.with(|c| {
        testkit::repo_and_thread(c)?;
        testkit::Thread { id: "side", ..Default::default() }.insert(c)?;
        c.execute("UPDATE agents_threads SET side_of_thread_id = 't1' WHERE id = 'side'", [])?;
        let bare = insert_run(c, "no checkpoint", "done", None, Some("e"))?;
        assert!(matches!(check_sync(c, "t1", bare, true), Err(AppError::Invalid(_))), "files need a start checkpoint");
        assert!(check_sync(c, "t1", bare, false).is_ok(), "the conversation alone can still be rewound");
        assert!(matches!(check_sync(c, "side", bare, false), Err(AppError::Invalid(_))), "the run is another thread's");
        let live = insert_run(c, "live", "working", Some("s"), None)?;
        assert!(matches!(check_sync(c, "t1", live, false), Err(AppError::Invalid(_))), "an unfinished run");
        assert!(matches!(check_sync(c, "t1", bare, false), Err(AppError::Conflict(_))), "a run is live");
        c.execute("UPDATE agents_runs SET state = 'done' WHERE id = ?1", [live])?;
        c.execute("UPDATE agents_runs SET rewound_at = 'x' WHERE id = ?1", [bare])?;
        assert!(matches!(check_sync(c, "t1", bare, false), Err(AppError::Invalid(_))), "already rewound");
        c.execute("INSERT INTO agents_runs(thread_id, prompt, state) VALUES ('side', 'q', 'working')", [])?;
        assert!(matches!(check_sync(c, "t1", live, true), Err(AppError::Conflict(_))), "a side chat is live in the worktree");
        assert!(check_sync(c, "t1", live, false).is_ok(), "the conversation is only this thread's");
        Ok(())
    })
    .unwrap();
}

#[tokio::test]
async fn a_rewind_needs_its_checkpoint_and_the_threads_branch() {
    let (repo, db) = setup("rw-branch");
    let (_, second, _) = two_runs(&repo, &db).await;
    repo.git(&["checkout", "-q", "-b", "elsewhere"]);
    let err = rewind(&db, input(second, true, true)).await.unwrap_err();
    assert!(matches!(err, AppError::Invalid(ref m) if m.contains("elsewhere")), "{err}");
    repo.git(&["checkout", "-q", "main"]);
    db.with(move |c| {
        c.execute("UPDATE agents_runs SET start_sha = '0123456789012345678901234567890123456789' WHERE id = ?1", [second])?;
        Ok(())
    })
    .unwrap();
    let err = rewind(&db, input(second, true, true)).await.unwrap_err();
    assert!(matches!(err, AppError::Invalid(_)), "{err}");
    db.with(move |c| {
        assert_eq!(lifecycle::latest_rewind(c, "t1")?, None, "nothing recorded");
        Ok(())
    })
    .unwrap();
}

#[test]
fn the_note_keeps_the_newest_runs_within_its_cap() {
    let long = "x".repeat(2_000);
    let runs: Vec<(String, Option<String>)> = (0..30).map(|i| (format!("ask {i} {long}"), Some(format!("did {i} {long}")))).collect();
    let note = rewind_note::note(&runs, true);
    assert!(note.chars().count() < 4_600, "{}", note.chars().count());
    assert!(note.contains("ask 29") && !note.contains("ask 0 "), "newest kept");
    assert!(note.contains("older runs left out") && note.contains("put back"));
    assert!(rewind_note::note(&[], false).contains("no earlier runs"));
    let sent = rewind_note::prepend("NOTE", "do it");
    assert!(sent.starts_with("NOTE") && sent.ends_with("do it"));
}
