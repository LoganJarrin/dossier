//! Run checkpoints. When a run starts (before `claude` spawns) and when it
//! ends (any outcome), the thread's worktree is snapshotted into a commit
//! object and kept alive by `refs/dossier/runs/<run_id>/start|end`. The
//! snapshot goes through a throwaway index (`GIT_INDEX_FILE`), so the
//! worktree's own index, HEAD, branch and files are never touched. Diffing
//! the two commits shows exactly what that run changed, whatever was pulled
//! or committed before it. Failures are logged; they never fail a run.
//! Approach adapted from t3code apps/server/src/vcs/GitVcsDriver.ts (MIT).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::jobs;
use crate::core::proc;
use crate::core::text::tail;

use super::git::{git, GIT_TIMEOUT};

const REF_PREFIX: &str = "refs/dossier/runs/";
/// Put before `--all` so history walks skip the checkpoint commits.
pub const EXCLUDE_FROM_ALL: &str = "--exclude=refs/dossier/*";
/// `commit-tree` refuses to run without an identity, and the owner's may be unset.
const IDENTITY: [(&str, &str); 4] = [
    ("GIT_AUTHOR_NAME", "Dossier"),
    ("GIT_AUTHOR_EMAIL", "dossier@localhost"),
    ("GIT_COMMITTER_NAME", "Dossier"),
    ("GIT_COMMITTER_EMAIL", "dossier@localhost"),
];
/// Attachments and other Dossier files in the worktree are not the agent's work.
const EXCLUDE_DOSSIER: &str = ":(exclude).dossier";
const SWEEP_JOB: &str = "agents.checkpoint_sweep";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Start,
    End,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::Start => "start",
            Phase::End => "end",
        }
    }

    fn column(self) -> &'static str {
        match self {
            Phase::Start => "start_sha",
            Phase::End => "end_sha",
        }
    }
}

pub fn ref_name(run_id: i64, phase: Phase) -> String {
    format!("{REF_PREFIX}{run_id}/{}", phase.as_str())
}

/// `refs/dossier/runs/12/start` → 12.
pub fn run_id_of_ref(name: &str) -> Option<i64> {
    name.trim().strip_prefix(REF_PREFIX)?.split('/').next()?.parse().ok()
}

pub(super) async fn git_env(dir: &Path, args: &[&str], envs: &[(&str, &str)]) -> AppResult<String> {
    let out = proc::exec_with("git", dir, args, envs, None, GIT_TIMEOUT).await?;
    if out.ok() {
        Ok(out.stdout)
    } else {
        Err(AppError::External(format!("git {} failed: {}", args.first().copied().unwrap_or(""), tail(&out.stderr, 400))))
    }
}

fn temp_index(tag: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    std::env::temp_dir().join(format!("dossier-checkpoint-{}-{tag}-{nanos}.index", std::process::id()))
}

fn remove_index(index: &Path) {
    let lock = PathBuf::from(format!("{}.lock", index.display()));
    for p in [index, lock.as_path()] {
        let _ = std::fs::remove_file(p);
    }
}

/// HEAD's commit, None while the branch has no commits yet.
pub(super) async fn head(dir: &Path) -> Option<String> {
    git(dir, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]).await.ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// Commit the worktree as it is now (tracked and untracked files, minus
/// ignored ones and `.dossier/`) with HEAD as parent, without moving any ref.
pub async fn commit_worktree(dir: &Path, message: &str) -> AppResult<String> {
    let index = temp_index(&message.replace(' ', "-"));
    let out = commit_with_index(dir, message, &index).await;
    remove_index(&index);
    out
}

async fn commit_with_index(dir: &Path, message: &str, index: &Path) -> AppResult<String> {
    let parent = head(dir).await;
    let idx = index.to_string_lossy().to_string();
    let mut envs: Vec<(&str, &str)> = vec![("GIT_INDEX_FILE", idx.as_str())];
    envs.extend(IDENTITY);
    // Starting from a copy of the real index keeps its stat data, so `add`
    // only re-hashes files that changed instead of the whole tree.
    let real = git(dir, &["rev-parse", "--git-path", "index"]).await?;
    let real = PathBuf::from(real.trim());
    let real = if real.is_absolute() { real } else { dir.join(real) };
    if std::fs::copy(&real, index).is_err() {
        match &parent {
            Some(h) => git_env(dir, &["read-tree", h], &envs).await?,
            None => git_env(dir, &["read-tree", "--empty"], &envs).await?,
        };
    }
    git_env(dir, &["add", "-A", "--", ".", EXCLUDE_DOSSIER], &envs).await?;
    let tree = git_env(dir, &["write-tree"], &envs).await?;
    let mut args = vec!["commit-tree", "--no-gpg-sign", "-m", message];
    if let Some(p) = &parent {
        args.extend(["-p", p.as_str()]);
    }
    args.push(tree.trim());
    let sha = git_env(dir, &args, &envs).await?;
    Ok(sha.trim().to_string())
}

/// Snapshot the worktree and point `refs/dossier/runs/<run_id>/<phase>` at it.
pub async fn snapshot(dir: &Path, run_id: i64, phase: Phase) -> AppResult<String> {
    let sha = commit_worktree(dir, &format!("dossier run {run_id} {}", phase.as_str())).await?;
    git(dir, &["update-ref", &ref_name(run_id, phase), &sha]).await?;
    Ok(sha)
}

fn stored_sha(c: &Connection, run_id: i64, phase: Phase) -> AppResult<Option<String>> {
    let sql = format!("SELECT {} FROM agents_runs WHERE id = ?1", phase.column());
    Ok(c.query_row(&sql, [run_id], |r| r.get::<_, Option<String>>(0)).optional()?.flatten())
}

fn set_sha(c: &Connection, run_id: i64, phase: Phase, sha: &str) -> AppResult<()> {
    c.execute(&format!("UPDATE agents_runs SET {} = ?2 WHERE id = ?1", phase.column()), params![run_id, sha])?;
    Ok(())
}

/// Take and store one checkpoint; any failure is logged and swallowed.
/// A run driven again after a pause or restart keeps its first start.
pub async fn record(db: &Db, run_id: i64, dir: &Path, phase: Phase) {
    if !dir.is_dir() {
        return;
    }
    if phase == Phase::Start {
        if let Ok(Some(_)) = db.call(move |c| stored_sha(c, run_id, Phase::Start)).await {
            return;
        }
    }
    let sha = match snapshot(dir, run_id, phase).await {
        Ok(sha) => sha,
        Err(e) => {
            log::warn!("agents: {} checkpoint for run {run_id} failed: {e}", phase.as_str());
            return;
        }
    };
    if let Err(e) = db.call(move |c| set_sha(c, run_id, phase, &sha)).await {
        log::warn!("agents: could not store the {} checkpoint of run {run_id}: {e}", phase.as_str());
    }
}

/// Delete the checkpoint refs of `run_ids` in the repository at `repo_dir`
/// (refs are shared by all of its worktrees). Returns how many went.
pub async fn delete_refs(repo_dir: &Path, run_ids: &[i64]) -> AppResult<usize> {
    if run_ids.is_empty() {
        return Ok(0);
    }
    let wanted: HashSet<i64> = run_ids.iter().copied().collect();
    let listed = git(repo_dir, &["for-each-ref", "--format=%(refname)", REF_PREFIX]).await?;
    let doomed: Vec<&str> = listed.lines().map(str::trim).filter(|r| run_id_of_ref(r).is_some_and(|id| wanted.contains(&id))).collect();
    if doomed.is_empty() {
        return Ok(0);
    }
    let script: String = doomed.iter().map(|r| format!("delete {r}\n")).collect();
    let out = proc::exec_with("git", repo_dir, &["update-ref", "--stdin"], &[], Some(script.as_bytes()), GIT_TIMEOUT).await?;
    if !out.ok() {
        return Err(AppError::External(format!("git update-ref failed: {}", tail(&out.stderr, 400))));
    }
    Ok(doomed.len())
}

fn ids(c: &Connection, sql: &str, arg: &str) -> AppResult<Vec<i64>> {
    let mut st = c.prepare(sql)?;
    let rows = st.query_map([arg], |r| r.get::<_, i64>(0))?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

pub fn run_ids_for_thread(c: &Connection, thread_id: &str) -> AppResult<Vec<i64>> {
    ids(c, "SELECT id FROM agents_runs WHERE thread_id = ?1 ORDER BY id", thread_id)
}

pub fn run_ids_for_worktree(c: &Connection, worktree_path: &str) -> AppResult<Vec<i64>> {
    ids(c, "SELECT r.id FROM agents_runs r JOIN agents_threads t ON t.id = r.thread_id WHERE t.worktree_path = ?1 ORDER BY r.id", worktree_path)
}

/// Forget the SHAs once their refs are gone: git may collect the commits.
fn clear_shas(c: &Connection, run_ids: &[i64]) -> AppResult<()> {
    let mut st = c.prepare("UPDATE agents_runs SET start_sha = NULL, end_sha = NULL WHERE id = ?1")?;
    for id in run_ids {
        st.execute([id])?;
    }
    Ok(())
}

async fn forget(db: &Db, repo_dir: &Path, run_ids: Vec<i64>) {
    if run_ids.is_empty() {
        return;
    }
    if let Err(e) = delete_refs(repo_dir, &run_ids).await {
        log::warn!("agents: could not delete checkpoint refs in {}: {e}", repo_dir.display());
        return;
    }
    if let Err(e) = db.call(move |c| clear_shas(c, &run_ids)).await {
        log::warn!("agents: could not clear checkpoint SHAs: {e}");
    }
}

/// The thread is merged and archived (or its worktree removed): drop its runs' checkpoints.
pub async fn forget_thread(db: &Db, repo_dir: &Path, thread_id: &str) {
    let tid = thread_id.to_string();
    match db.call(move |c| run_ids_for_thread(c, &tid)).await {
        Ok(ids) => forget(db, repo_dir, ids).await,
        Err(e) => log::warn!("agents: checkpoint cleanup for thread {thread_id}: {e}"),
    }
    if let Err(e) = super::rewind::delete_thread_refs(repo_dir, thread_id, None).await {
        log::warn!("agents: could not delete the rewind refs of thread {thread_id}: {e}");
    }
}

/// A worktree was removed: drop the checkpoints of every run that used it.
pub async fn forget_worktree(db: &Db, repo_dir: &Path, worktree_path: &str) {
    let path = worktree_path.to_string();
    match db.call(move |c| run_ids_for_worktree(c, &path)).await {
        Ok(ids) => forget(db, repo_dir, ids).await,
        Err(e) => log::warn!("agents: checkpoint cleanup for {worktree_path}: {e}"),
    }
    super::rewind::forget_worktree(db, repo_dir, worktree_path).await;
}

/// Runs among `run_ids` whose checkpoints nobody can open any more: the run
/// is gone, its thread's PR merged, or its worktree no longer exists.
pub fn dead_runs(c: &Connection, run_ids: &[i64], exists: impl Fn(&str) -> bool) -> AppResult<Vec<i64>> {
    let mut st = c.prepare(
        "SELECT t.worktree_path, COALESCE((SELECT m.pr_state = 'merged' FROM agents_thread_merge m WHERE m.thread_id = t.id), 0)
         FROM agents_runs r JOIN agents_threads t ON t.id = r.thread_id WHERE r.id = ?1",
    )?;
    let mut dead = Vec::new();
    for id in run_ids {
        let row = st.query_row([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?))).optional()?;
        match row {
            Some((path, merged)) if !merged && exists(&path) => {}
            _ => dead.push(*id),
        }
    }
    Ok(dead)
}

/// Catch refs the direct cleanups missed (a worktree removed by Storage or
/// by hand, a merge seen by the CI poll): delete every dead run's refs.
pub async fn sweep(db: &Db) -> AppResult<usize> {
    let repos: Vec<String> = db
        .call(|c| {
            let mut st = c.prepare("SELECT path FROM agents_repos")?;
            let rows = st.query_map([], |r| r.get::<_, String>(0))?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        })
        .await?;
    let mut removed = 0;
    for repo in repos {
        let dir = PathBuf::from(&repo);
        if !dir.is_dir() {
            continue;
        }
        match super::rewind::sweep_repo(db, &dir).await {
            Ok(n) => removed += n,
            Err(e) => log::warn!("agents: rewind ref sweep in {repo}: {e}"),
        }
        let Ok(listed) = git(&dir, &["for-each-ref", "--format=%(refname)", REF_PREFIX]).await else { continue };
        let found: Vec<i64> = listed.lines().filter_map(run_id_of_ref).collect::<HashSet<_>>().into_iter().collect();
        if found.is_empty() {
            continue;
        }
        let dead = db.call(move |c| dead_runs(c, &found, |p| Path::new(p).is_dir())).await?;
        match delete_refs(&dir, &dead).await {
            Ok(n) => {
                removed += n;
                let _ = db.call(move |c| clear_shas(c, &dead)).await;
            }
            Err(e) => log::warn!("agents: checkpoint sweep in {repo}: {e}"),
        }
    }
    Ok(removed)
}

pub fn start_sweep(db: Db) {
    let schedule = jobs::Every { first: Duration::from_secs(10 * 60), every: Duration::from_secs(24 * 60 * 60), needs_network: false };
    jobs::spawn(SWEEP_JOB, schedule, move || {
        let db = db.clone();
        async move { sweep(&db).await }
    });
}

#[cfg(test)]
#[path = "checkpoints_tests.rs"]
pub(super) mod tests;
