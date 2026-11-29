//! Forking a thread from one of its runs: a new thread in the same repo, on
//! a new worktree branched from that run's end state, whose first run
//! resumes the source's Claude session with `--fork-session` (a copy under a
//! new session id, so the source keeps its own). The CLI copies the whole
//! session as it is now, not the conversation up to an earlier run.

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use tauri::{AppHandle, State};

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

use super::git::git;
use super::lifecycle::{self, Lineage, NewThread};
use super::model::{Run, Thread};
use super::repos;
use super::store;
use super::supervisor::Supervisor;
use super::thread_title;
use super::threads::{check_prompt, derive_title};
use super::worktrees;
use super::AgentsState;

#[derive(Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ForkInput {
    pub source_thread_id: String,
    /// The run whose end state the new worktree starts from.
    pub run_id: i64,
    /// The fork's first message.
    pub prompt: String,
}

/// "Fork from here": a new thread on its own worktree, carrying the
/// conversation so far.
#[tauri::command]
#[specta::specta]
pub async fn agents_thread_fork(state: State<'_, AppState>, agents: State<'_, AgentsState>, input: ForkInput) -> AppResult<Thread> {
    fork_thread(&agents.app, &state.db, &agents.supervisor, input).await
}

/// Why a run can't be forked from, checked before any worktree is made.
pub fn check_fork(source: &Thread, run: &Run, session_started: bool) -> AppResult<()> {
    if run.thread_id != source.id {
        return Err(AppError::invalid("that run belongs to another thread"));
    }
    if source.side_of_thread_id.is_some() {
        return Err(AppError::invalid("a side chat can't be forked; fork its thread instead"));
    }
    if !run.state.is_terminal() {
        return Err(AppError::invalid("wait for the run to finish before forking from it"));
    }
    if !session_started {
        return Err(AppError::invalid("this thread has no Claude conversation to fork yet"));
    }
    Ok(())
}

pub async fn fork_thread(app: &AppHandle, db: &Db, supervisor: &Supervisor, input: ForkInput) -> AppResult<Thread> {
    check_prompt(&input.prompt)?;
    let (sid, run_id) = (input.source_thread_id.clone(), input.run_id);
    let (source, run, repo, started) = db
        .call(move |c| {
            let source = store::get_thread(c, &sid)?;
            let run = store::get_run(c, run_id)?;
            let repo = store::get_repo(c, source.repo_id)?;
            let started = store::session_started(c, &source.id)?;
            Ok((source, run, repo, started))
        })
        .await?;
    check_fork(&source, &run, started)?;
    if !repo.enabled {
        return Err(AppError::invalid(format!("{} is disabled in Settings", repo.name)));
    }
    let start = fork_start_point(repos::repo_dir(&repo), Path::new(&source.worktree_path), run.id).await?;
    let title = derive_title(&input.prompt);
    let thread_id = uuid::Uuid::new_v4().to_string();
    let suffix: String = thread_id.chars().take(4).collect();
    let slug = worktrees::unique_slug(&title, &suffix);
    let (path, branch) = worktrees::create(&repo, &slug, &start).await?;
    let new = NewThread {
        id: thread_id,
        repo_id: repo.id,
        title,
        branch,
        worktree_path: path.to_string_lossy().to_string(),
        base_ref: source.base_ref.clone(),
        session_id: uuid::Uuid::new_v4().to_string(),
        model: source.model,
        permission_mode: source.permission_mode.clone(),
        title_source: thread_title::SOURCE_PROMPT,
        effort: source.effort.clone(),
        images: Vec::new(),
        lineage: Lineage {
            forked_from_thread_id: Some(source.id.clone()),
            forked_from_run_id: Some(run.id),
            side_of_thread_id: None,
            fork_session_id: Some(source.session_id.clone()),
        },
    };
    let thread = lifecycle::create_thread(app, db, new, input.prompt).await?;
    supervisor.enqueue();
    Ok(thread)
}

/// The run's end checkpoint ref, written by the checkpoint code.
pub fn end_ref(run_id: i64) -> String {
    format!("refs/dossier/runs/{run_id}/end")
}

/// Where a fork's worktree starts: the run's end checkpoint when one was
/// recorded, else the source worktree's HEAD (its uncommitted changes stay
/// behind). Refs are shared by every worktree, so the checkpoint is read
/// from the main checkout.
pub async fn fork_start_point(repo_dir: &Path, source_worktree: &Path, run_id: i64) -> AppResult<String> {
    let checkpoint = format!("{}^{{commit}}", end_ref(run_id));
    if let Ok(sha) = git(repo_dir, &["rev-parse", "--verify", "--quiet", &checkpoint]).await {
        if !sha.trim().is_empty() {
            return Ok(sha.trim().to_string());
        }
    }
    if !source_worktree.is_dir() {
        return Err(AppError::invalid("the thread's worktree is gone, so there is nothing to branch the fork from"));
    }
    let head = git(source_worktree, &["rev-parse", "HEAD"]).await?;
    Ok(head.trim().to_string())
}

/// The session a thread's next launch should fork, while it has none of its
/// own yet (cleared by `store::set_session_id`).
pub fn pending_source(c: &Connection, thread_id: &str) -> AppResult<Option<String>> {
    Ok(c
        .query_row("SELECT fork_session_id FROM agents_threads WHERE id = ?1", [thread_id], |r| r.get::<_, Option<String>>(0))
        .optional()?
        .flatten()
        .filter(|s| !s.is_empty()))
}

/// The system prompt note for a forked thread: the carried conversation
/// happened in the source's worktree, and this thread works in its own.
pub fn fork_note_sync(c: &Connection, thread: &Thread) -> AppResult<Option<String>> {
    let Some(source_id) = thread.forked_from_thread_id.as_deref() else { return Ok(None) };
    let source: Option<String> = c.query_row("SELECT worktree_path FROM agents_threads WHERE id = ?1", [source_id], |r| r.get(0)).optional()?;
    Ok(Some(fork_note(source.as_deref(), &thread.worktree_path, &thread.branch)))
}

pub fn fork_note(source_worktree: Option<&str>, worktree: &str, branch: &str) -> String {
    let earlier = match source_worktree {
        Some(p) => format!("happened in another worktree ({p}); paths there belong to that thread"),
        None => "happened in another worktree".to_string(),
    };
    format!(
        "This thread is a fork. The conversation before the fork {earlier}. You now work in {worktree} on branch {branch}, \
         which started from the state at the fork; make every change here."
    )
}

/// A thread's title by id, for "Forked from …" and "Side chat of …".
pub fn title_of(c: &Connection, thread_id: &str) -> AppResult<Option<String>> {
    Ok(c.query_row("SELECT title FROM agents_threads WHERE id = ?1", params![thread_id], |r| r.get(0)).optional()?)
}

/// Where Claude Code keeps session transcripts.
fn projects_dir() -> Option<PathBuf> {
    let base = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).or_else(|| dirs::home_dir().map(|h| h.join(".claude")))?;
    Some(base.join("projects"))
}

/// `<projects>/<any project>/<session>.jsonl`, the session's transcript.
pub fn transcript_in(projects: &Path, session_id: &str) -> Option<PathBuf> {
    uuid::Uuid::parse_str(session_id).ok()?;
    let name = format!("{session_id}.jsonl");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(projects).ok()?.filter_map(|e| e.ok().map(|e| e.path())).collect();
    dirs.sort();
    dirs.into_iter().map(|d| d.join(&name)).find(|p| p.is_file())
}

/// What a fork passes to `--resume`: the source transcript's path when it
/// is found (the CLI loads a `.jsonl` path directly, so a fork in another
/// worktree doesn't depend on the CLI finding a session recorded under a
/// different folder), else the session id.
pub async fn session_ref(session_id: &str) -> String {
    let sid = session_id.to_string();
    let found = tokio::task::spawn_blocking(move || projects_dir().and_then(|p| transcript_in(&p, &sid))).await.ok().flatten();
    match found {
        Some(p) => p.to_string_lossy().to_string(),
        None => session_id.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::agents::lifecycle::{create_sync, transition_sync};
    use crate::modules::agents::routing::ModelChoice;
    use crate::modules::agents::state::RunState;
    use crate::modules::agents::testkit;

    fn fork_row(id: &str, lineage: Lineage) -> NewThread {
        NewThread {
            id: id.into(),
            repo_id: 1,
            title: "Fork".into(),
            branch: "dossier/fork".into(),
            worktree_path: format!("/tmp/{id}"),
            base_ref: "main".into(),
            session_id: format!("{id}-session"),
            model: ModelChoice::Opus,
            permission_mode: "acceptEdits".into(),
            title_source: "prompt",
            effort: None,
            images: Vec::new(),
            lineage,
        }
    }

    #[test]
    fn a_fork_records_where_it_came_from_and_forks_once() {
        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo_and_thread(c)?;
            let src_run = lifecycle::queue_run(c, "t1", "first")?.run_id;
            let lineage = Lineage {
                forked_from_thread_id: Some("t1".into()),
                forked_from_run_id: Some(src_run),
                side_of_thread_id: None,
                fork_session_id: Some("src-session".into()),
            };
            let (fork, changed) = create_sync(c, &fork_row("f1", lineage), "carry on")?;
            assert_eq!(fork.forked_from_thread_id.as_deref(), Some("t1"));
            assert_eq!(fork.forked_from_run_id, Some(src_run));
            assert_eq!(fork.side_of_thread_id, None);
            assert_eq!(title_of(c, "t1")?.as_deref(), Some("T"));
            assert_eq!(pending_source(c, "f1")?.as_deref(), Some("src-session"));
            assert!(!store::session_started(c, "f1")?);

            for s in [RunState::Starting, RunState::Working] {
                transition_sync(c, changed.run_id, s, None)?;
            }
            store::insert_event(c, changed.run_id, 0, "system", Some("init"), "{}")?;
            store::set_session_id(c, "f1", "new-session")?;
            assert_eq!(pending_source(c, "f1")?, None, "once the CLI reports the fork's session, later launches resume it");
            assert_eq!(store::get_thread(c, "f1")?.session_id, "new-session");
            assert_eq!(pending_source(c, "t1")?, None, "a plain thread never forks");
            assert_eq!(pending_source(c, "nope")?, None);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn a_clear_on_a_fork_that_never_started_drops_the_fork() {
        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo(c, "r", None)?;
            let lineage = Lineage { forked_from_thread_id: Some("t0".into()), fork_session_id: Some("src".into()), ..Default::default() };
            let (_, changed) = create_sync(c, &fork_row("f2", lineage), "go")?;
            c.execute("UPDATE agents_runs SET new_session = 1 WHERE id = ?1", [changed.run_id])?;
            assert!(store::begin_new_session(c, changed.run_id)?);
            assert_eq!(pending_source(c, "f2")?, None);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn forking_needs_a_finished_run_of_the_thread_with_a_session() {
        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo_and_thread(c)?;
            testkit::Thread { id: "t2", worktree: "/tmp/wt2", ..Default::default() }.insert(c)?;
            let run_id = lifecycle::queue_run(c, "t1", "x")?.run_id;
            let other = lifecycle::queue_run(c, "t2", "y")?.run_id;
            let t1 = store::get_thread(c, "t1")?;
            let queued = store::get_run(c, run_id)?;
            assert!(matches!(check_fork(&t1, &queued, true), Err(AppError::Invalid(_))), "a queued run has no end state yet");
            for s in [RunState::Starting, RunState::Working, RunState::Done] {
                transition_sync(c, run_id, s, None)?;
            }
            let done = store::get_run(c, run_id)?;
            assert!(check_fork(&t1, &done, true).is_ok());
            assert!(matches!(check_fork(&t1, &done, false), Err(AppError::Invalid(_))), "no session to carry");
            assert!(matches!(check_fork(&t1, &store::get_run(c, other)?, true), Err(AppError::Invalid(_))));
            let mut side = t1.clone();
            side.side_of_thread_id = Some("t2".into());
            assert!(matches!(check_fork(&side, &done, true), Err(AppError::Invalid(_))));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn a_session_transcript_is_found_in_any_project_folder() {
        let base = std::env::temp_dir().join(format!("dossier-fork-projects-{}", std::process::id()));
        let sid = "0b7f3c1e-8a52-4d0e-9a4b-5f6c7d8e9f01";
        std::fs::create_dir_all(base.join("-Users-x-worktrees-a")).unwrap();
        std::fs::create_dir_all(base.join("-Users-x-worktrees-b")).unwrap();
        assert_eq!(transcript_in(&base, sid), None);
        let file = base.join("-Users-x-worktrees-b").join(format!("{sid}.jsonl"));
        std::fs::write(&file, "{}\n").unwrap();
        assert_eq!(transcript_in(&base, sid), Some(file));
        assert_eq!(transcript_in(&base, "../../etc/passwd"), None, "only a session uuid is looked up");
        assert_eq!(transcript_in(&base.join("missing"), sid), None);
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(end_ref(42), "refs/dossier/runs/42/end");
        let note = fork_note(Some("/w/source"), "/w/fork", "dossier/fork");
        assert!(note.contains("/w/source") && note.contains("/w/fork on branch dossier/fork"));
    }
}
