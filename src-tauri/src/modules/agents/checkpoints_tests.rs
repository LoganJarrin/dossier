use super::*;
use std::process::Command;

use crate::modules::agents::testkit;

/// A throwaway git repository with one commit of `a.txt`; deleted on drop.
pub(crate) struct TempRepo(pub PathBuf);

impl Drop for TempRepo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl TempRepo {
    pub(crate) fn new(name: &str, commit: bool) -> TempRepo {
        let dir = std::env::temp_dir().join(format!("dossier-ckpt-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let repo = TempRepo(dir);
        repo.git(&["init", "-q", "-b", "main"]);
        repo.git(&["config", "user.name", "Test"]);
        repo.git(&["config", "user.email", "test@example.com"]);
        repo.git(&["config", "commit.gpgsign", "false"]);
        if commit {
            repo.write("a.txt", "one\ntwo\n");
            repo.git(&["add", "a.txt"]);
            repo.git(&["commit", "-q", "-m", "first"]);
        }
        repo
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    pub(crate) fn write(&self, rel: &str, body: &str) {
        let p = self.0.join(rel);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(p, body).unwrap();
    }

    /// `git <args>` that must succeed. Optional locks are off so `status`
    /// never refreshes the index behind the test's back.
    pub(crate) fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git").args(args).current_dir(&self.0).env("GIT_OPTIONAL_LOCKS", "0").output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn index_bytes(&self) -> Vec<u8> {
        std::fs::read(self.0.join(".git/index")).unwrap_or_default()
    }

    fn refs(&self) -> Vec<String> {
        let s = self.git(&["for-each-ref", "--format=%(refname)", REF_PREFIX]);
        s.lines().map(str::to_string).collect()
    }
}

#[test]
fn ref_names_round_trip() {
    assert_eq!(ref_name(12, Phase::Start), "refs/dossier/runs/12/start");
    assert_eq!(run_id_of_ref("refs/dossier/runs/12/end"), Some(12));
    assert_eq!(run_id_of_ref("refs/heads/main"), None);
    assert_eq!(run_id_of_ref("refs/dossier/runs/x/end"), None);
}

#[tokio::test]
async fn snapshot_leaves_index_head_branch_and_files_untouched() {
    let repo = TempRepo::new("untouched", true);
    repo.write(".gitignore", "*.log\n");
    repo.git(&["add", ".gitignore"]);
    repo.git(&["commit", "-q", "-m", "ignore logs"]);
    repo.write("a.txt", "one\nchanged\n");
    repo.write("staged.txt", "staged\n");
    repo.git(&["add", "staged.txt"]);
    repo.write("new.txt", "untracked\n");
    repo.write("debug.log", "ignored\n");
    repo.write(".dossier/attachments/x.png", "not the agent's work\n");

    let index = repo.index_bytes();
    let head = repo.git(&["rev-parse", "HEAD"]);
    let branch = repo.git(&["symbolic-ref", "HEAD"]);
    let status = repo.git(&["status", "--porcelain", "--untracked-files=all"]);

    let sha = snapshot(repo.path(), 7, Phase::Start).await.unwrap();

    assert_eq!(repo.index_bytes(), index, "the real index is not rewritten");
    assert_eq!(repo.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(repo.git(&["symbolic-ref", "HEAD"]), branch);
    assert_eq!(repo.git(&["status", "--porcelain", "--untracked-files=all"]), status);
    assert_eq!(std::fs::read_to_string(repo.path().join("a.txt")).unwrap(), "one\nchanged\n");

    assert_eq!(repo.git(&["rev-parse", "refs/dossier/runs/7/start"]), sha);
    assert_eq!(repo.git(&["rev-parse", &format!("{sha}^")]), head, "HEAD is the parent");
    let files = repo.git(&["ls-tree", "-r", "--name-only", &sha]);
    let files: Vec<&str> = files.lines().collect();
    assert_eq!(files, vec![".gitignore", "a.txt", "new.txt", "staged.txt"]);
    assert_eq!(repo.git(&["show", &format!("{sha}:a.txt")]), "one\nchanged");
}

#[tokio::test]
async fn snapshot_works_before_the_first_commit() {
    let repo = TempRepo::new("unborn", false);
    repo.write("a.txt", "hello\n");
    let sha = snapshot(repo.path(), 1, Phase::End).await.unwrap();
    assert_eq!(repo.git(&["ls-tree", "-r", "--name-only", &sha]), "a.txt");
    assert_eq!(repo.git(&["rev-list", "--count", &sha]), "1", "no parent");
    assert!(repo.git(&["status", "--porcelain"]).contains("?? a.txt"), "a.txt is still untracked");
}

#[tokio::test]
async fn start_to_end_shows_only_the_runs_edits() {
    let repo = TempRepo::new("only-run", true);
    // Pulled in before the run: not the run's work.
    repo.write("pulled.txt", "from upstream\n");
    repo.git(&["add", "pulled.txt"]);
    repo.git(&["commit", "-q", "-m", "pulled"]);
    repo.write("dirty-before.txt", "already here\n");
    let start = snapshot(repo.path(), 3, Phase::Start).await.unwrap();
    // The run edits one file, commits a new one and leaves another untracked.
    repo.write("a.txt", "one\nthree\n");
    repo.write("committed.txt", "by the agent\n");
    repo.git(&["add", "committed.txt"]);
    repo.git(&["commit", "-q", "-m", "agent commit"]);
    repo.write("left.txt", "untracked\n");
    let end = snapshot(repo.path(), 3, Phase::End).await.unwrap();
    let changed = repo.git(&["diff", "--name-only", &start, &end]);
    assert_eq!(changed.lines().collect::<Vec<_>>(), vec!["a.txt", "committed.txt", "left.txt"]);
}

#[tokio::test]
async fn delete_refs_removes_only_the_named_runs() {
    let repo = TempRepo::new("delete", true);
    for id in [1, 2] {
        snapshot(repo.path(), id, Phase::Start).await.unwrap();
        snapshot(repo.path(), id, Phase::End).await.unwrap();
    }
    assert_eq!(repo.refs().len(), 4);
    assert_eq!(delete_refs(repo.path(), &[1, 99]).await.unwrap(), 2);
    assert_eq!(repo.refs(), vec!["refs/dossier/runs/2/end", "refs/dossier/runs/2/start"]);
    assert_eq!(delete_refs(repo.path(), &[]).await.unwrap(), 0);
}

#[tokio::test]
async fn record_keeps_the_first_start_and_forget_worktree_cleans_up() {
    let repo = TempRepo::new("record", true);
    let wt = repo.path().to_string_lossy().to_string();
    let db = crate::modules::test_db();
    let run = db
        .with(|c| {
            testkit::repo(c, "r", None)?;
            testkit::Thread { worktree: &wt, ..Default::default() }.insert(c)?;
            c.execute("INSERT INTO agents_runs(thread_id, prompt, state) VALUES ('t1', 'x', 'working')", [])?;
            Ok(c.last_insert_rowid())
        })
        .unwrap();
    record(&db, run, repo.path(), Phase::Start).await;
    let first = db.with(|c| stored_sha(c, run, Phase::Start)).unwrap().unwrap();
    repo.write("a.txt", "edited before a pause\n");
    record(&db, run, repo.path(), Phase::Start).await;
    assert_eq!(db.with(|c| stored_sha(c, run, Phase::Start)).unwrap().as_deref(), Some(first.as_str()), "a resumed run keeps its start");
    record(&db, run, repo.path(), Phase::End).await;
    assert!(db.with(|c| stored_sha(c, run, Phase::End)).unwrap().is_some());
    assert_eq!(repo.refs().len(), 2);

    forget_worktree(&db, repo.path(), &wt).await;
    assert!(repo.refs().is_empty());
    assert_eq!(db.with(|c| stored_sha(c, run, Phase::Start)).unwrap(), None);
    assert_eq!(db.with(|c| stored_sha(c, run, Phase::End)).unwrap(), None);
}

#[test]
fn dead_runs_are_gone_merged_or_without_a_worktree() {
    let db = crate::modules::test_db();
    db.with(|c| {
        testkit::repo(c, "r", None)?;
        testkit::Thread { id: "live", worktree: "/wt/live", ..Default::default() }.insert(c)?;
        testkit::Thread { id: "gone", worktree: "/wt/gone", ..Default::default() }.insert(c)?;
        testkit::Thread { id: "merged", worktree: "/wt/merged", ..Default::default() }.insert(c)?;
        for (id, t) in [(1, "live"), (2, "gone"), (3, "merged")] {
            c.execute("INSERT INTO agents_runs(id, thread_id, prompt, state) VALUES (?1, ?2, 'x', 'done')", params![id, t])?;
        }
        c.execute("INSERT INTO agents_thread_merge(thread_id, pr_state) VALUES ('merged', 'merged')", [])?;
        let dead = dead_runs(c, &[1, 2, 3, 4], |p| p != "/wt/gone")?;
        assert_eq!(dead, vec![2, 3, 4]);
        Ok(())
    })
    .unwrap();
}

#[tokio::test]
async fn history_walks_can_skip_checkpoint_commits() {
    let repo = TempRepo::new("walk", true);
    repo.write("a.txt", "edited\n");
    snapshot(repo.path(), 4, Phase::End).await.unwrap();
    assert!(repo.git(&["log", "--all", "--format=%s"]).contains("dossier run 4 end"));
    assert_eq!(repo.git(&["log", EXCLUDE_FROM_ALL, "--all", "--format=%s"]), "first");
}
