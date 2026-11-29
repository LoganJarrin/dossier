use std::path::{Path, PathBuf};
use std::process::Command;

use super::*;

fn facts_behind() -> PullFacts {
    PullFacts {
        fetched: true,
        local: Some("aaa".into()),
        remote: Some("bbb".into()),
        behind_by_ff: true,
        remote_in_local: false,
        main_on_default: true,
        main_clean: true,
    }
}

#[test]
fn decisions() {
    let act = |f: PullFacts| decide("main", &f).action;
    assert_eq!(act(facts_behind()), PullAction::FastForward);
    assert_eq!(act(PullFacts { main_clean: false, ..facts_behind() }), PullAction::UseRemote, "a dirty main checkout is never touched");
    assert_eq!(act(PullFacts { main_on_default: false, ..facts_behind() }), PullAction::UseRemote, "nor one on another branch");
    assert_eq!(act(PullFacts { fetched: false, ..facts_behind() }), PullAction::Nothing, "a failed fetch keeps the local branch");
    assert_eq!(act(PullFacts { remote: None, ..facts_behind() }), PullAction::Nothing);
    assert_eq!(act(PullFacts { local: None, ..facts_behind() }), PullAction::UseRemote);
    assert_eq!(act(PullFacts { remote: Some("aaa".into()), ..facts_behind() }), PullAction::Nothing, "up to date");
    assert_eq!(act(PullFacts { behind_by_ff: false, remote_in_local: true, ..facts_behind() }), PullAction::Nothing, "local is ahead");
    assert_eq!(act(PullFacts { behind_by_ff: false, ..facts_behind() }), PullAction::Nothing, "diverged: left alone");
    assert!(decide("main", &facts_behind()).note.contains("fast-forwarded"));
    assert!(decide("main", &PullFacts { main_clean: false, ..facts_behind() }).note.contains("local changes"));
}

/// A bare `origin`, the main checkout cloned from it and a second clone that
/// pushes new commits; all deleted on drop.
struct Remote {
    root: PathBuf,
}

impl Drop for Remote {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").args(args).current_dir(dir).env("GIT_OPTIONAL_LOCKS", "0").output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn configure(dir: &Path) {
    git(dir, &["config", "user.name", "Test"]);
    git(dir, &["config", "user.email", "test@example.com"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
}

impl Remote {
    fn new(name: &str) -> Remote {
        let root = std::env::temp_dir().join(format!("dossier-pull-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let r = Remote { root };
        git(&r.root, &["init", "-q", "--bare", "-b", "main", "origin.git"]);
        git(&r.root, &["init", "-q", "-b", "main", "main"]);
        configure(&r.main());
        std::fs::write(r.main().join("a.txt"), "one\n").unwrap();
        git(&r.main(), &["add", "a.txt"]);
        git(&r.main(), &["commit", "-q", "-m", "first"]);
        let origin = r.root.join("origin.git").to_string_lossy().to_string();
        git(&r.main(), &["remote", "add", "origin", &origin]);
        git(&r.main(), &["push", "-q", "origin", "main"]);
        git(&r.root, &["clone", "-q", &origin, "other"]);
        configure(&r.other());
        r
    }

    fn main(&self) -> PathBuf {
        self.root.join("main")
    }

    fn other(&self) -> PathBuf {
        self.root.join("other")
    }

    /// A commit pushed to origin from the other clone; returns its SHA.
    fn push_upstream(&self, file: &str) -> String {
        std::fs::write(self.other().join(file), "upstream\n").unwrap();
        git(&self.other(), &["add", file]);
        git(&self.other(), &["commit", "-q", "-m", "upstream"]);
        git(&self.other(), &["push", "-q", "origin", "main"]);
        git(&self.other(), &["rev-parse", "HEAD"])
    }

    fn head(&self) -> String {
        git(&self.main(), &["rev-parse", "HEAD"])
    }
}

#[tokio::test]
async fn a_clean_main_checkout_behind_origin_is_fast_forwarded() {
    let r = Remote::new("ff");
    let upstream = r.push_upstream("b.txt");
    let point = prepare(&r.main(), "r", "main").await;
    assert_eq!(point, StartPoint::local("main"));
    assert_eq!(r.head(), upstream);
    assert!(r.main().join("b.txt").exists());
}

#[tokio::test]
async fn a_dirty_main_checkout_is_left_alone_and_the_worktree_starts_from_origin() {
    let r = Remote::new("dirty");
    let before = r.head();
    let upstream = r.push_upstream("b.txt");
    std::fs::write(r.main().join("scratch.txt"), "mine\n").unwrap();
    let point = prepare(&r.main(), "r", "main").await;
    assert_eq!((point.git_ref.as_str(), point.name.as_str()), ("refs/remotes/origin/main", "origin/main"));
    assert_eq!(r.head(), before, "never touched");
    assert_eq!(git(&r.main(), &["rev-parse", "refs/remotes/origin/main"]), upstream, "but origin/main was fetched");
    assert!(r.main().join("scratch.txt").exists());
}

#[tokio::test]
async fn a_main_checkout_on_another_branch_is_left_alone() {
    let r = Remote::new("other-branch");
    git(&r.main(), &["checkout", "-q", "-b", "wip"]);
    let before = git(&r.main(), &["rev-parse", "refs/heads/main"]);
    r.push_upstream("b.txt");
    let point = prepare(&r.main(), "r", "main").await;
    assert_eq!(point.name, "origin/main");
    assert_eq!(git(&r.main(), &["rev-parse", "refs/heads/main"]), before);
    assert_eq!(git(&r.main(), &["symbolic-ref", "--short", "HEAD"]), "wip");
}

#[tokio::test]
async fn up_to_date_ahead_and_unreachable_origins_use_the_local_branch() {
    let r = Remote::new("same");
    let before = r.head();
    assert_eq!(prepare(&r.main(), "r", "main").await, StartPoint::local("main"));
    assert_eq!(r.head(), before);

    std::fs::write(r.main().join("c.txt"), "local\n").unwrap();
    git(&r.main(), &["add", "c.txt"]);
    git(&r.main(), &["commit", "-q", "-m", "local only"]);
    let ahead = r.head();
    let f = facts(&r.main(), "main").await;
    assert!(f.fetched && f.remote_in_local && !f.behind_by_ff);
    assert_eq!(prepare(&r.main(), "r", "main").await, StartPoint::local("main"));
    assert_eq!(r.head(), ahead);

    git(&r.main(), &["remote", "set-url", "origin", "/nonexistent/dossier-origin.git"]);
    let f = facts(&r.main(), "main").await;
    assert!(!f.fetched);
    assert_eq!(prepare(&r.main(), "r", "main").await, StartPoint::local("main"));
}

#[tokio::test]
async fn diverged_branches_are_left_alone() {
    let r = Remote::new("diverged");
    r.push_upstream("b.txt");
    std::fs::write(r.main().join("c.txt"), "local\n").unwrap();
    git(&r.main(), &["add", "c.txt"]);
    git(&r.main(), &["commit", "-q", "-m", "local only"]);
    let before = r.head();
    let f = facts(&r.main(), "main").await;
    assert!(f.fetched && !f.behind_by_ff && !f.remote_in_local);
    assert_eq!(prepare(&r.main(), "r", "main").await, StartPoint::local("main"));
    assert_eq!(r.head(), before);
}
