//! "Rewind to before this run" on a finished run of a thread. Following
//! t3code (apps/server/src/orchestration-v2/CheckpointRollbackService.ts),
//! the conversation is rewound first, then the files, and every refusal is
//! checked before any file changes.
//!
//! Conversation: the CLI can't cut a session at an earlier message, so the
//! rewound runs are marked and the thread's next run starts a fresh Claude
//! session (as `/clear` does) whose first prompt carries a summary of the
//! earlier runs (rewind_note.rs).
//!
//! Files (optional): the worktree goes back to the run's start checkpoint.
//! First the worktree is snapshotted (checkpoints::commit_worktree, parent
//! HEAD) and kept by `refs/dossier/rewind/<thread>/<millis>`, the undo
//! point. Then, when the checkpoint's parent isn't HEAD (commits made since
//! the run started), `git reset --soft` moves the branch back to it; the
//! checkpoint tree is read into the index and written out, untracked files
//! that aren't in it are cleaned (never ignored files, never `.dossier/`),
//! and a mixed reset leaves files that were untracked at the start
//! untracked again. Undo runs the same steps towards the undo point.
//! What was staged (versus only changed) is not kept.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::proc;
use crate::core::AppState;

use super::checkpoints::{commit_worktree, git_env, head};
use super::git::{git, GIT_TIMEOUT};
use super::lifecycle::{self, NewRewind, ThreadUpdated};
use super::model::{Run, Thread};
use super::queries::{active_runs, Scope};
use super::store;
use super::AgentsState;

const REF_PREFIX: &str = "refs/dossier/rewind/";
/// Changed paths listed when the owner's edits stop a rewind.
const MAX_PATHS: usize = 200;

#[derive(Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RewindInput {
    pub thread_id: String,
    /// The run to go back to before; it and every later run are rewound.
    pub run_id: i64,
    /// Also put the worktree's files back to the run's start checkpoint.
    pub files: bool,
    /// Go ahead although files changed since the last run ended.
    pub force: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RewindResult {
    /// False when nothing changed because files in the worktree changed
    /// since the last run ended (`changed_paths`); ask, then send `force`.
    pub done: bool,
    pub changed_paths: Vec<String>,
    /// How many more changed paths there are than listed.
    pub more_paths: i64,
    /// No end checkpoint to compare with, so `changed_paths` lists every
    /// path the rewind would change.
    pub baseline_missing: bool,
    /// Commits the rewind would undo that are already on the remote branch
    /// (`<short sha> <subject>`, newest first); ask, then send `force`.
    pub pushed_commits: Vec<String>,
    /// The conversation was rewound but putting the files back failed.
    pub warning: Option<String>,
}

/// The thread's rewind that "Undo rewind" would undo.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RewindInfo {
    pub id: i64,
    pub run_id: i64,
    /// Whether the files were rewound too.
    pub files: bool,
    pub created_at: String,
}

/// "Rewind to before this run".
#[tauri::command]
#[specta::specta]
pub async fn agents_run_rewind(state: State<'_, AppState>, agents: State<'_, AgentsState>, input: RewindInput) -> AppResult<RewindResult> {
    let (out, changed) = rewind(&state.db, input).await?;
    lifecycle::announce(&agents.app, &changed);
    Ok(out)
}

/// "Undo rewind": the thread's newest rewind, while no run started since.
#[tauri::command]
#[specta::specta]
pub async fn agents_rewind_undo(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String, force: bool) -> AppResult<RewindResult> {
    let (out, changed) = undo(&state.db, thread_id, force).await?;
    lifecycle::announce(&agents.app, &changed);
    Ok(out)
}

/// What a rewind works from, read in one go.
#[derive(Debug, Clone)]
pub struct Plan {
    pub thread: Thread,
    pub run: Run,
    pub last_run_id: i64,
    /// What the worktree should hold if nobody touched it since the last run.
    pub baseline: Option<String>,
}

/// Every refusal that needs only the database.
pub fn check_sync(c: &Connection, thread_id: &str, run_id: i64, files: bool) -> AppResult<Plan> {
    let thread = store::get_thread(c, thread_id)?;
    let run = store::get_run(c, run_id)?;
    if run.thread_id != thread.id {
        return Err(AppError::invalid("that run belongs to another thread"));
    }
    if thread.side_of_thread_id.is_some() {
        return Err(AppError::invalid("a side chat can't be rewound"));
    }
    if !run.state.is_terminal() {
        return Err(AppError::invalid("wait for the run to finish before rewinding to before it"));
    }
    if run.rewound_at.is_some() {
        return Err(AppError::invalid("this run was already rewound"));
    }
    let scope = if files { Scope::Worktree(&thread.worktree_path) } else { Scope::Thread(&thread.id) };
    if active_runs(c, scope)? > 0 {
        return Err(AppError::Conflict("a run is live or waiting in this worktree; stop it (and any side chat) before rewinding".into()));
    }
    if files && run.start_sha.is_none() {
        return Err(AppError::invalid("this run has no start checkpoint, so its files can't be put back; choose Rewind conversation only"));
    }
    let last_run_id = lifecycle::last_run_id(c, &thread.id)?;
    let baseline = if files { baseline(c, &thread.id, last_run_id)? } else { None };
    Ok(Plan { thread, run, last_run_id, baseline })
}

/// What the worktree held when Dossier last left it: after a files rewind
/// (or its undo) with no run since, that state; otherwise the newest run's
/// end checkpoint.
pub fn baseline(c: &Connection, thread_id: &str, last_run_id: i64) -> AppResult<Option<String>> {
    let rewound: Option<(Option<String>, Option<String>, Option<String>)> = c
        .query_row(
            "SELECT target_sha, undo_sha, undone_at FROM agents_rewinds WHERE thread_id = ?1 AND files = 1 AND last_run_id = ?2 ORDER BY id DESC LIMIT 1",
            params![thread_id, last_run_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    if let Some((target, undo, undone)) = rewound {
        return Ok(if undone.is_some() { undo } else { target });
    }
    Ok(c.query_row("SELECT end_sha FROM agents_runs WHERE id = ?1", [last_run_id], |r| r.get::<_, Option<String>>(0)).optional()?.flatten())
}

pub fn undo_info(c: &Connection, thread_id: &str) -> AppResult<Option<RewindInfo>> {
    Ok(lifecycle::undoable(c, thread_id)?.map(|r| RewindInfo { id: r.id, run_id: r.run_id, files: r.files, created_at: r.created_at }))
}

/// The git checks before a restore, and the snapshot taken for undo.
#[derive(Debug, Clone)]
pub struct Preflight {
    pub snapshot: String,
    pub changed: Vec<String>,
    pub baseline_missing: bool,
    pub pushed: Vec<String>,
}

impl Preflight {
    /// Something the owner should see before going ahead.
    pub fn needs_confirm(&self) -> bool {
        !self.changed.is_empty() || !self.pushed.is_empty()
    }

    fn refusal(&self) -> RewindResult {
        RewindResult {
            done: false,
            changed_paths: self.changed.iter().take(MAX_PATHS).cloned().collect(),
            more_paths: self.changed.len().saturating_sub(MAX_PATHS) as i64,
            baseline_missing: self.baseline_missing,
            pushed_commits: self.pushed.clone(),
            warning: None,
        }
    }
}

async fn commit_of(dir: &Path, rev: &str) -> Option<String> {
    let spec = format!("{rev}^{{commit}}");
    git(dir, &["rev-parse", "--verify", "--quiet", &spec]).await.ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// NUL-separated paths changed between two commits, `.dossier/` left out.
async fn changed_paths(dir: &Path, from: &str, to: &str) -> AppResult<Vec<String>> {
    let out = git_env(dir, &["diff", "--no-renames", "--name-only", "-z", from, to, "--", ".", ":(exclude).dossier"], &[]).await?;
    Ok(out.split('\0').filter(|p| !p.is_empty()).map(str::to_string).collect())
}

/// Refuse before touching anything: the worktree is gone, the target is
/// gone, the worktree is on another branch, or the target predates the
/// branch's first commit. Then snapshot the worktree and list what changed
/// since `baseline` (or, with none, everything the restore would change).
pub async fn preflight(dir: &Path, branch: &str, target: &str, baseline: Option<&str>) -> AppResult<Preflight> {
    if !dir.is_dir() {
        return Err(AppError::invalid("the thread's worktree is gone, so its files can't be put back"));
    }
    if commit_of(dir, target).await.is_none() {
        return Err(AppError::invalid("the checkpoint to go back to no longer exists in the repository"));
    }
    if !branch.is_empty() && branch != "HEAD" {
        let current = git(dir, &["symbolic-ref", "--quiet", "--short", "HEAD"]).await.unwrap_or_default();
        if current.trim() != branch {
            let on = if current.trim().is_empty() { "a detached HEAD".to_string() } else { current.trim().to_string() };
            return Err(AppError::invalid(format!("the worktree is on {on}, not the thread's branch {branch}; switch back before rewinding files")));
        }
    }
    if commit_of(dir, &format!("{target}^")).await.is_none() && head(dir).await.is_some() {
        return Err(AppError::invalid(
            "the branch had no commits when this run started, and Dossier won't remove its first commit; choose Rewind conversation only",
        ));
    }
    let snapshot = commit_worktree(dir, "dossier rewind undo").await?;
    let known = match baseline {
        Some(b) => commit_of(dir, b).await,
        None => None,
    };
    let (from, baseline_missing) = match &known {
        Some(b) => (b.as_str(), false),
        None => (target, true),
    };
    let changed = changed_paths(dir, from, &snapshot).await?;
    let pushed = pushed_commits(dir, branch, target).await?;
    Ok(Preflight { snapshot, changed, baseline_missing, pushed })
}

/// The branch's remote copy: its upstream, else `origin/<branch>`; None
/// when there is neither (or the worktree is detached).
async fn remote_branch(dir: &Path, branch: &str) -> Option<String> {
    if branch.is_empty() || branch == "HEAD" {
        return None;
    }
    if let Ok(up) = git(dir, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"]).await {
        if let Some(sha) = commit_of(dir, up.trim()).await {
            return Some(sha);
        }
    }
    commit_of(dir, &format!("refs/remotes/origin/{branch}")).await
}

/// Commits a restore to `target` would take off the branch (those between
/// its parent and HEAD) that the remote branch already has, newest first.
pub async fn pushed_commits(dir: &Path, branch: &str, target: &str) -> AppResult<Vec<String>> {
    let Some(parent) = commit_of(dir, &format!("{target}^")).await else { return Ok(Vec::new()) };
    if head(dir).await.as_deref() == Some(parent.as_str()) {
        return Ok(Vec::new());
    }
    let Some(remote) = remote_branch(dir, branch).await else { return Ok(Vec::new()) };
    let not_parent = format!("^{parent}");
    let on_remote = git(dir, &["rev-list", &remote, &not_parent]).await?;
    let on_remote: std::collections::HashSet<&str> = on_remote.lines().map(str::trim).collect();
    if on_remote.is_empty() {
        return Ok(Vec::new());
    }
    let undone = git(dir, &["log", "--format=%H%x09%h %s", "HEAD", &not_parent]).await?;
    Ok(undone
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(full, _)| on_remote.contains(full.trim()))
        .map(|(_, shown)| shown.to_string())
        .collect())
}

fn millis() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

/// `refs/dossier/rewind/<thread>/`, the id reduced to characters a ref name always allows.
pub fn thread_ref_prefix(thread_id: &str) -> String {
    let safe: String = thread_id.chars().map(|ch| if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' { ch } else { '_' }).collect();
    format!("{REF_PREFIX}{safe}/")
}

/// Point a new undo ref at `snapshot` and drop the thread's older ones
/// (only the newest rewind can be undone).
pub async fn save_undo_point(dir: &Path, thread_id: &str, snapshot: &str) -> AppResult<String> {
    let name = format!("{}{}", thread_ref_prefix(thread_id), millis());
    git(dir, &["update-ref", &name, snapshot]).await?;
    delete_thread_refs(dir, thread_id, Some(&name)).await?;
    Ok(name)
}

/// Delete the thread's undo refs, except `keep`.
pub async fn delete_thread_refs(dir: &Path, thread_id: &str, keep: Option<&str>) -> AppResult<usize> {
    let listed = git(dir, &["for-each-ref", "--format=%(refname)", &thread_ref_prefix(thread_id)]).await?;
    let doomed: Vec<&str> = listed.lines().map(str::trim).filter(|r| !r.is_empty() && Some(*r) != keep).collect();
    if doomed.is_empty() {
        return Ok(0);
    }
    let script: String = doomed.iter().map(|r| format!("delete {r}\n")).collect();
    let out = proc::exec_with("git", dir, &["update-ref", "--stdin"], &[], Some(script.as_bytes()), GIT_TIMEOUT).await?;
    if !out.ok() {
        return Err(AppError::External(format!("git update-ref failed: {}", crate::core::text::tail(&out.stderr, 400))));
    }
    Ok(doomed.len())
}

/// `refs/dossier/rewind/<thread>/<millis>` → the thread segment.
pub fn thread_of_ref(name: &str) -> Option<&str> {
    name.trim().strip_prefix(REF_PREFIX)?.split('/').next().filter(|s| !s.is_empty())
}

/// Thread segments among `ids` whose undo refs nobody can use any more:
/// the thread is gone, its PR merged, or its worktree no longer exists.
pub fn dead_threads(c: &Connection, ids: &[String], exists: impl Fn(&str) -> bool) -> AppResult<Vec<String>> {
    let mut st = c.prepare(
        "SELECT t.worktree_path, COALESCE((SELECT m.pr_state = 'merged' FROM agents_thread_merge m WHERE m.thread_id = t.id), 0)
         FROM agents_threads t WHERE t.id = ?1",
    )?;
    let mut dead = Vec::new();
    for id in ids {
        let row = st.query_row([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?))).optional()?;
        match row {
            Some((path, merged)) if !merged && exists(&path) => {}
            _ => dead.push(id.clone()),
        }
    }
    Ok(dead)
}

/// The daily sweep for one repository: delete the undo refs of dead threads.
pub async fn sweep_repo(db: &Db, repo_dir: &Path) -> AppResult<usize> {
    let listed = git(repo_dir, &["for-each-ref", "--format=%(refname)", REF_PREFIX]).await?;
    let found: Vec<String> = listed.lines().filter_map(thread_of_ref).map(str::to_string).collect::<std::collections::HashSet<_>>().into_iter().collect();
    if found.is_empty() {
        return Ok(0);
    }
    let dead = db.call(move |c| dead_threads(c, &found, |p| Path::new(p).is_dir())).await?;
    let mut removed = 0;
    for id in dead {
        removed += delete_thread_refs(repo_dir, &id, None).await?;
    }
    Ok(removed)
}

/// A worktree was removed: delete the undo refs of every thread that used it.
pub async fn forget_worktree(db: &Db, repo_dir: &Path, worktree_path: &str) {
    let path = worktree_path.to_string();
    let ids = db.call(move |c| {
        let mut st = c.prepare("SELECT id FROM agents_threads WHERE worktree_path = ?1")?;
        let rows = st.query_map(params![path], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    });
    match ids.await {
        Ok(ids) => {
            for id in ids {
                if let Err(e) = delete_thread_refs(repo_dir, &id, None).await {
                    log::warn!("agents: could not delete the rewind refs of thread {id}: {e}");
                }
            }
        }
        Err(e) => log::warn!("agents: rewind ref cleanup for {worktree_path}: {e}"),
    }
}

/// Make the worktree, HEAD and index match the snapshot commit `target`:
/// HEAD (and the branch) at its parent, the files as in its tree, files it
/// doesn't have removed unless ignored or under `.dossier/`, and the index
/// at HEAD so files untracked then are untracked again.
pub async fn restore_to(dir: &Path, target: &str) -> AppResult<()> {
    let parent = commit_of(dir, &format!("{target}^")).await;
    if let Some(p) = &parent {
        if head(dir).await.as_deref() != Some(p.as_str()) {
            git(dir, &["reset", "-q", "--soft", p]).await?;
        }
    }
    git(dir, &["read-tree", target]).await?;
    git(dir, &["checkout-index", "-a", "-f"]).await?;
    git(dir, &["clean", "-f", "-d", "-q", "-e", "/.dossier"]).await?;
    git(dir, &["reset", "-q"]).await?;
    Ok(())
}

/// Rewind; the changes to announce come back with the result.
pub async fn rewind(db: &Db, input: RewindInput) -> AppResult<(RewindResult, Vec<ThreadUpdated>)> {
    let (tid, rid, files) = (input.thread_id.clone(), input.run_id, input.files);
    let plan = db.call(move |c| check_sync(c, &tid, rid, files)).await?;
    let dir = PathBuf::from(&plan.thread.worktree_path);
    let mut new = NewRewind { thread_id: plan.thread.id.clone(), run_id: plan.run.id, last_run_id: plan.last_run_id, files, ..Default::default() };
    if files {
        let target = plan.run.start_sha.clone().ok_or_else(|| AppError::invalid("this run has no start checkpoint"))?;
        let pre = preflight(&dir, &plan.thread.branch, &target, plan.baseline.as_deref()).await?;
        if !input.force && pre.needs_confirm() {
            return Ok((pre.refusal(), Vec::new()));
        }
        new.undo_ref = Some(save_undo_point(&dir, &plan.thread.id, &pre.snapshot).await?);
        new.undo_sha = Some(pre.snapshot);
        new.target_sha = Some(target);
    }
    let target = new.target_sha.clone();
    let (_, changed) = db.call(move |c| lifecycle::rewind_sync(c, &new)).await?;
    let mut out = RewindResult { done: true, ..Default::default() };
    if let Some(target) = target {
        if let Err(e) = restore_to(&dir, &target).await {
            log::warn!("agents: rewinding the files of {} failed: {e}", dir.display());
            out.warning = Some(format!("The conversation was rewound, but putting the files back failed ({e}). Undo rewind returns everything to how it was."));
        }
    }
    Ok((out, vec![changed]))
}

/// Undo the thread's newest rewind: files (when it moved them) back to the
/// undo point first, then the conversation.
pub async fn undo(db: &Db, thread_id: String, force: bool) -> AppResult<(RewindResult, Vec<ThreadUpdated>)> {
    let tid = thread_id.clone();
    let (row, thread) = db
        .call(move |c| {
            let row = lifecycle::undoable(c, &tid)?.ok_or_else(|| AppError::Conflict("there is no rewind to undo, or a run started since".into()))?;
            let thread = store::get_thread(c, &tid)?;
            let scope = if row.files { Scope::Worktree(&thread.worktree_path) } else { Scope::Thread(&thread.id) };
            if active_runs(c, scope)? > 0 {
                return Err(AppError::Conflict("a run is live or waiting in this worktree; stop it before undoing the rewind".into()));
            }
            Ok((row, thread))
        })
        .await?;
    let dir = PathBuf::from(&thread.worktree_path);
    if row.files {
        let undo_sha = row.undo_sha.clone().ok_or_else(|| AppError::Internal("the rewind kept no undo point".into()))?;
        let pre = preflight(&dir, &thread.branch, &undo_sha, row.target_sha.as_deref()).await?;
        if !force && pre.needs_confirm() {
            return Ok((pre.refusal(), Vec::new()));
        }
        restore_to(&dir, &undo_sha).await?;
    }
    let id = row.id;
    let changed = db.call(move |c| lifecycle::undo_rewind_sync(c, id)).await?;
    if row.files {
        if let Err(e) = delete_thread_refs(&dir, &thread.id, None).await {
            log::warn!("agents: could not delete the undo ref of thread {}: {e}", thread.id);
        }
    }
    Ok((RewindResult { done: true, ..Default::default() }, vec![changed]))
}

#[cfg(test)]
#[path = "rewind_tests.rs"]
mod tests;
