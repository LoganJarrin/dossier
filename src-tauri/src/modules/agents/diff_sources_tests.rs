use super::*;
use crate::modules::agents::checkpoints::tests::TempRepo;
use crate::modules::agents::checkpoints::{snapshot, Phase};

fn paths(files: &[FileDiff]) -> Vec<&str> {
    files.iter().map(|f| f.path.as_str()).collect()
}

#[test]
fn sha_validation() {
    assert!(check_sha("abc1234").is_ok());
    assert!(check_sha("0123456789abcdef0123456789abcdef01234567").is_ok());
    assert!(check_sha("ABCDEF0").is_ok());
    assert!(check_sha("abc123").is_err(), "too short");
    assert!(check_sha("0123456789abcdef0123456789abcdef012345678").is_err(), "too long");
    assert!(check_sha("abc123g").is_err(), "not hex");
    assert!(check_sha("--force").is_err());
    assert!(check_sha("HEAD~1").is_err());
    assert!(check_sha("").is_err());
}

#[tokio::test]
async fn commits_must_be_on_the_branch() {
    let repo = TempRepo::new("reach", true);
    let first = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["checkout", "-q", "-b", "other"]);
    repo.write("other.txt", "elsewhere\n");
    repo.git(&["add", "other.txt"]);
    repo.git(&["commit", "-q", "-m", "other"]);
    let other = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["checkout", "-q", "main"]);

    assert_eq!(resolve_commit(repo.path(), &first[..7]).await.unwrap(), first);
    assert!(resolve_commit(repo.path(), &other).await.unwrap_err().to_string().contains("not on this thread's branch"));
    assert!(resolve_commit(repo.path(), "deadbeefdeadbeef").await.is_err(), "unknown commit");
    assert!(resolve_commit(repo.path(), "HEAD").await.is_err(), "names are refused");
}

#[tokio::test]
async fn commit_diff_against_parent_and_root() {
    let repo = TempRepo::new("commit", true);
    let root = repo.git(&["rev-parse", "HEAD"]);
    repo.write("a.txt", "one\nthree\n");
    repo.write("b.txt", "bee\n");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-q", "-m", "second"]);
    let second = repo.git(&["rev-parse", "HEAD"]);

    let v = commit_diff(repo.path(), &second, false).await.unwrap();
    assert_eq!(paths(&v), vec!["a.txt", "b.txt"]);
    assert_eq!((v[0].insertions, v[0].deletions), (1, 1));
    let v = commit_diff(repo.path(), &root, false).await.unwrap();
    assert_eq!(paths(&v), vec!["a.txt"]);
    assert_eq!(v[0].status, "added");

    let log = branch_commits(repo.path(), &root).await.unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].sha, second);
    assert_eq!(log[0].subject, "second");
}

#[tokio::test]
async fn uncommitted_includes_untracked_and_can_ignore_whitespace() {
    let repo = TempRepo::new("uncommitted", true);
    repo.write("a.txt", "one\n  two\n");
    repo.write("new.txt", "fresh\n");
    let v = worktree_diff(repo.path(), "HEAD", false).await.unwrap();
    assert_eq!(paths(&v), vec!["a.txt", "new.txt"]);
    assert_eq!(v[1].status, "untracked");
    let v = worktree_diff(repo.path(), "HEAD", true).await.unwrap();
    assert_eq!(paths(&v), vec!["new.txt"], "a whitespace-only edit is hidden with -w");
}

#[tokio::test]
async fn run_diff_between_checkpoints() {
    let repo = TempRepo::new("rundiff", true);
    repo.write("before.txt", "pulled earlier\n");
    repo.git(&["add", "before.txt"]);
    repo.git(&["commit", "-q", "-m", "pulled"]);
    let start = snapshot(repo.path(), 5, Phase::Start).await.unwrap();
    repo.write("a.txt", "one\nedited\n");
    repo.write("made.txt", "by the run\n");
    let end = snapshot(repo.path(), 5, Phase::End).await.unwrap();

    let d = run_diff(repo.path(), 5, Some(&start), Some(&end), false, false).await.unwrap();
    assert!(d.available && !d.live);
    assert_eq!(paths(&d.files), vec!["a.txt", "made.txt"]);
    assert_eq!(run_diff_stat(repo.path(), &start, &end).await, Some(RunDiffStat { files: 2, insertions: 2, deletions: 1 }));

    repo.write("later.txt", "still going\n");
    let d = run_diff(repo.path(), 5, Some(&start), None, true, false).await.unwrap();
    assert!(d.live);
    assert_eq!(paths(&d.files), vec!["a.txt", "later.txt", "made.txt"]);
    assert!(repo.git(&["for-each-ref", "refs/dossier/runs/5/"]).lines().count() == 2, "the live view moves no ref");

    let none = run_diff(repo.path(), 5, None, None, false, false).await.unwrap();
    assert!(!none.available);
    assert_eq!(none.reason.as_deref(), Some(NO_CHECKPOINT));
    let gone = run_diff(repo.path(), 5, Some("0123456789abcdef0123456789abcdef01234567"), Some(&end), false, false).await.unwrap();
    assert!(!gone.available);
}
