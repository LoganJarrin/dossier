use std::path::{Path, PathBuf};
use std::process::Command;

use chrono::TimeZone;
use rusqlite::params;

use super::*;
use crate::modules::agents::lifecycle::{queue_run, settle_thread_sync, SettleReason};
use crate::modules::agents::{merge_store, testkit};

fn qualifying() -> PathFacts {
    PathFacts { exists: true, is_main: false, under_worktrees: true, all_settled_or_archived: true, merged: true, inactive_days: Some(1), busy: false, standing: false }
}

fn clean_git() -> GitFacts {
    GitFacts { branch: Ok(Some("dossier/fix-a1b2".into())), dirty: Ok(false), unpushed: Ok(Unpushed::Ahead(0)) }
}

#[test]
fn what_qualifies() {
    assert_eq!(qualifies(&qualifying(), 14), Some(RemoveReason::Merged));
    assert_eq!(qualifies(&PathFacts { all_settled_or_archived: false, ..qualifying() }, 14), None, "merged but a thread on it is still open");
    assert_eq!(qualifies(&PathFacts { merged: false, ..qualifying() }, 14), None, "settled but not merged, and recent");
    let idle = PathFacts { all_settled_or_archived: false, merged: false, inactive_days: Some(15), ..qualifying() };
    assert_eq!(qualifies(&idle, 14), Some(RemoveReason::Inactive { days: 15 }));
    assert_eq!(qualifies(&PathFacts { inactive_days: Some(14), ..idle.clone() }, 14), None, "more than N days, not N");
    assert_eq!(qualifies(&idle, 0), None, "0 turns the inactivity rule off");
    assert_eq!(qualifies(&PathFacts { inactive_days: None, ..idle.clone() }, 14), None, "unknown activity never counts");
    assert_eq!(qualifies(&qualifying(), 0), Some(RemoveReason::Merged), "the merged rule stays with the setting at 0");
    assert_eq!(qualifies(&PathFacts { exists: false, ..qualifying() }, 14), None, "nothing on disk to remove");
    assert_eq!(qualifies(&PathFacts { standing: true, inactive_days: Some(400), ..idle.clone() }, 14), None, "a standing thread's worktree is never removed for inactivity");
    assert_eq!(qualifies(&PathFacts { standing: true, inactive_days: Some(400), ..qualifying() }, 14), Some(RemoveReason::Merged), "the merged rule still applies");
}

#[test]
fn paths_mark_worktrees_of_standing_threads() {
    let db = crate::modules::test_db();
    db.with(|c| {
        testkit::repo(c, "r", None)?;
        testkit::Thread { id: "ci", worktree: "/tmp/wt-ci", ..Default::default() }.insert(c)?;
        testkit::Thread { id: "plain", worktree: "/tmp/wt-plain", ..Default::default() }.insert(c)?;
        c.execute("INSERT INTO agents_standing_threads(kind, owner_id, repo_id, thread_id) VALUES ('ci', 0, 1, 'ci')", [])?;
        let rows = paths(c)?;
        let standing = |p: &str| rows.iter().find(|r| r.path == p).unwrap().standing;
        assert!(standing("/tmp/wt-ci"));
        assert!(!standing("/tmp/wt-plain"));
        Ok(())
    })
    .unwrap();
}

#[test]
fn each_refusal_keeps_the_worktree() {
    let keep = |f: PathFacts, g: GitFacts| match decide(&f, 14, || g) {
        Decision::Keep(RemoveReason::Merged, k) => k,
        other => panic!("expected a keep, got {other:?}"),
    };
    assert_eq!(decide(&qualifying(), 14, clean_git), Decision::Remove(RemoveReason::Merged));
    assert_eq!(decide(&PathFacts { merged: false, ..qualifying() }, 14, || panic!("git is not asked about a path that doesn't qualify")), Decision::Skip);

    assert_eq!(keep(PathFacts { is_main: true, ..qualifying() }, clean_git()), KeepReason::MainCheckout);
    assert_eq!(keep(PathFacts { under_worktrees: false, ..qualifying() }, clean_git()), KeepReason::OutsideWorktrees);
    assert_eq!(keep(PathFacts { busy: true, ..qualifying() }, clean_git()), KeepReason::Busy);
    assert_eq!(keep(qualifying(), GitFacts { dirty: Ok(true), ..clean_git() }), KeepReason::Uncommitted);
    assert_eq!(keep(qualifying(), GitFacts { unpushed: Ok(Unpushed::Ahead(2)), ..clean_git() }), KeepReason::Unpushed { commits: 2 });
    assert_eq!(keep(qualifying(), GitFacts { unpushed: Ok(Unpushed::Missing(3)), ..clean_git() }), KeepReason::NotOnRemote { commits: 3 });
    assert_eq!(keep(qualifying(), GitFacts { branch: Ok(None), ..clean_git() }), KeepReason::NotAgentBranch, "detached");
    assert_eq!(keep(qualifying(), GitFacts { branch: Ok(Some("my-experiment".into())), ..clean_git() }), KeepReason::NotAgentBranch);
    for g in [
        GitFacts { branch: Err("boom".into()), ..clean_git() },
        GitFacts { dirty: Err("boom".into()), ..clean_git() },
        GitFacts { unpushed: Err("boom".into()), ..clean_git() },
    ] {
        assert_eq!(keep(qualifying(), g), KeepReason::GitError { message: "boom".into() }, "a git error never reads as clean");
    }
    assert_eq!(decide(&qualifying(), 14, || GitFacts { unpushed: Ok(Unpushed::Missing(0)), ..clean_git() }), Decision::Remove(RemoveReason::Merged), "no remote branch and nothing beyond the base");
}

#[test]
fn paths_group_threads_and_need_every_thread_settled_or_archived() {
    let db = crate::modules::test_db();
    db.with(|c| {
        testkit::repo(c, "r", None)?;
        testkit::repo(c, "off", None)?;
        c.execute("UPDATE agents_repos SET enabled = 0 WHERE name = 'off'", [])?;
        testkit::Thread { id: "a", worktree: "/tmp/wt-a", archived: true, ..Default::default() }.insert(c)?;
        testkit::Thread { id: "a-side", worktree: "/tmp/wt-a", ..Default::default() }.insert(c)?;
        c.execute("UPDATE agents_threads SET side_of_thread_id = 'a' WHERE id = 'a-side'", [])?;
        testkit::Thread { id: "b", worktree: "/tmp/wt-b", ..Default::default() }.insert(c)?;
        testkit::Thread { id: "c", worktree: "/tmp/wt-c", ..Default::default() }.insert(c)?;
        testkit::Thread { id: "d", repo_id: 2, worktree: "/tmp/wt-d", archived: true, ..Default::default() }.insert(c)?;
        for (id, at) in [("a", "2026-11-01T00:00:00.000Z"), ("a-side", "2026-11-02T00:00:00.000Z"), ("b", "2026-11-03T00:00:00.000Z"), ("c", "2026-11-04T00:00:00.000Z")] {
            c.execute("UPDATE agents_threads SET updated_at = ?2 WHERE id = ?1", params![id, at])?;
        }
        merge_store::set_pr(c, "a", 1, "u")?;
        merge_store::set_pr_state(c, "a", "merged")?;
        settle_thread_sync(c, "b", SettleReason::Owner, Utc::now())?;
        queue_run(c, "c", "go")?;

        let rows = paths(c)?;
        let by = |p: &str| rows.iter().find(|r| r.path == p).cloned();
        let a = by("/tmp/wt-a").expect("a");
        assert_eq!((a.all_settled_or_archived, a.merged, a.title.as_str(), a.busy), (false, true, "T", false), "an open side chat on the path counts");
        assert_eq!(a.last_activity, Some(Utc.with_ymd_and_hms(2026, 11, 2, 0, 0, 0).unwrap()), "the newest activity on the path");
        assert!(by("/tmp/wt-b").unwrap().all_settled_or_archived);
        assert!(by("/tmp/wt-c").unwrap().busy);
        assert!(by("/tmp/wt-d").is_none(), "disabled repos are left alone");

        c.execute("UPDATE agents_threads SET archived = 1 WHERE id = 'a-side'", [])?;
        assert!(paths(c)?.iter().find(|r| r.path == "/tmp/wt-a").unwrap().all_settled_or_archived);
        Ok(())
    })
    .unwrap();
}

/// A bare origin and a clone with a worktree on `dossier/x`; deleted on drop.
struct Fixture {
    root: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").args(args).current_dir(dir).env("GIT_OPTIONAL_LOCKS", "0").output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

impl Fixture {
    fn new(name: &str) -> Fixture {
        let root = std::env::temp_dir().join(format!("dossier-cleanup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let f = Fixture { root };
        git(&f.root, &["init", "-q", "--bare", "-b", "main", "origin.git"]);
        git(&f.root, &["init", "-q", "-b", "main", "repo"]);
        let repo = f.repo();
        for (k, v) in [("user.name", "Test"), ("user.email", "test@example.com"), ("commit.gpgsign", "false")] {
            git(&repo, &["config", k, v]);
        }
        std::fs::write(repo.join("a.txt"), "one\n").unwrap();
        git(&repo, &["add", "a.txt"]);
        git(&repo, &["commit", "-q", "-m", "first"]);
        let origin = f.root.join("origin.git").to_string_lossy().to_string();
        git(&repo, &["remote", "add", "origin", &origin]);
        git(&repo, &["push", "-q", "origin", "main"]);
        let wt = f.wt().to_string_lossy().to_string();
        git(&repo, &["worktree", "add", "-q", "--no-track", "-b", "dossier/x", &wt, "main"]);
        f
    }

    fn repo(&self) -> PathBuf {
        self.root.join("repo")
    }

    fn wt(&self) -> PathBuf {
        self.root.join("wt")
    }

    fn commit(&self, file: &str) {
        std::fs::write(self.wt().join(file), "work\n").unwrap();
        git(&self.wt(), &["add", file]);
        git(&self.wt(), &["commit", "-q", "-m", "work"]);
    }
}

#[tokio::test]
async fn git_facts_read_status_and_unpushed_commits() {
    let f = Fixture::new("facts");
    let wt = f.wt();
    assert_eq!(git_refusal(&git_facts(&wt, "main").await), None, "fresh worktree: nothing to lose");

    f.commit("b.txt");
    assert_eq!(git_facts(&wt, "main").await.unpushed, Ok(Unpushed::Missing(1)));
    assert_eq!(git_refusal(&git_facts(&wt, "main").await), Some(KeepReason::NotOnRemote { commits: 1 }));

    git(&wt, &["push", "-q", "origin", "dossier/x"]);
    assert_eq!(git_refusal(&git_facts(&wt, "main").await), None, "pushed");
    f.commit("c.txt");
    assert_eq!(git_refusal(&git_facts(&wt, "main").await), Some(KeepReason::Unpushed { commits: 1 }));
    git(&wt, &["push", "-q", "origin", "dossier/x"]);

    std::fs::write(wt.join("scratch.txt"), "untracked\n").unwrap();
    assert_eq!(git_refusal(&git_facts(&wt, "main").await), Some(KeepReason::Uncommitted), "untracked files count");
    std::fs::remove_file(wt.join("scratch.txt")).unwrap();

    git(&wt, &["checkout", "-q", "--detach"]);
    assert_eq!(git_refusal(&git_facts(&wt, "main").await), Some(KeepReason::NotAgentBranch));

    let gone = f.root.join("missing");
    assert!(matches!(git_refusal(&git_facts(&gone, "main").await), Some(KeepReason::GitError { .. })));
}

#[tokio::test]
async fn removal_takes_the_worktree_and_leaves_the_branch() {
    let f = Fixture::new("remove");
    let db = crate::modules::test_db();
    let wt = f.wt().to_string_lossy().to_string();
    remove(&db, &f.repo(), &wt).await.unwrap();
    assert!(!f.wt().exists());
    assert!(git(&f.repo(), &["branch", "--list", "dossier/x"]).contains("dossier/x"), "the branch (and its commits) stay");
}
