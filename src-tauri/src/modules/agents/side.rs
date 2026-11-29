//! Side chats (`/side <question>`, `/btw`): a quick question about a thread
//! that leaves the thread itself alone. A side chat is its own hidden thread
//! in the same worktree, forked from the thread's Claude session
//! (`--resume <session> --fork-session`) so it has the context, and run in
//! Plan mode with edit tools disallowed and a read-only permission policy
//! for anything the CLI asks about. The policy allow-lists commands, so it
//! keeps writes out as far as `policy::bash_is_safe` plus the refusals here
//! reach; it is not an OS-level read-only mount.
//! It queues like any run (so it counts toward the concurrency cap), shows
//! in a panel on the thread page, and is archived when the panel closes.

use std::path::Path;
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use tauri::{AppHandle, Manager, State};

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

use super::driver::DriverMsg;
use super::driver_cli::SIDE_MODE;
use super::lifecycle::{self, Lineage, NewThread};
use super::model::Thread;
use super::path_guard::{Denial, Roots};
use super::policy::{self, Decision};
use super::queries::{active_runs, Scope};
use super::store;
use super::supervisor::Supervisor;
use super::thread_title;
use super::threads::{check_prompt, derive_title};
use super::AgentsState;

/// Tools a side chat may use without asking: reading and searching only.
const SIDE_TOOLS: &[&str] = &["Read", "Glob", "Grep", "LS", "TodoWrite", "WebSearch", "WebFetch", "Task", "ToolSearch"];
/// Commands `policy::bash_is_safe` lets a normal run use that change the worktree.
const SIDE_WRITE_PREFIXES: &[&str] = &["git add", "git commit", "git restore", "git fetch", "git stash", "mkdir", "touch"];
/// Options of allowed commands that write, delete or run something else.
const SIDE_WRITE_FRAGMENTS: &[&str] = &[
    " -delete", " -exec", " -ok", " -fprint", "git branch -d", "git branch -D", "git branch -m", "git branch -M", "git branch -c",
    "git branch -C", "git branch -f", "git branch --delete", "git branch --move", "git branch --copy", "git branch --force", "sort -o",
    "sort --output", "system(",
];
/// The `Denial` reason that marks a side chat's own refusal.
const SIDE_REASON: &str = "not available in a read-only side chat";
/// How long closing waits for a live side run to stop before archiving.
const CLOSE_WAIT: Duration = Duration::from_secs(20);

/// A side chat's answer to a `can_use_tool` prompt: the path guard first,
/// then reading tools and read-only shell commands are allowed, questions
/// go to the owner, and everything else is refused.
pub fn decide(tool: &str, input: &Value, roots: &Roots, cwd: &Path) -> Decision {
    if let Decision::Deny(d) = policy::decide(tool, input, roots, cwd, true) {
        return Decision::Deny(d);
    }
    if tool == "AskUserQuestion" {
        return Decision::Ask;
    }
    if SIDE_TOOLS.contains(&tool) {
        return Decision::Allow;
    }
    if tool == "Bash" && read_only_bash(input["command"].as_str().unwrap_or(""), &roots.worktree) {
        return Decision::Allow;
    }
    Decision::Deny(Denial { target: tool.to_string(), reason: SIDE_REASON.to_string() })
}

fn read_only_bash(cmd: &str, worktree: &Path) -> bool {
    policy::bash_is_safe(cmd, worktree)
        && !SIDE_WRITE_FRAGMENTS.iter().any(|f| cmd.contains(f))
        && cmd
            .split(|c| c == '|' || c == ';' || c == '&')
            .map(str::trim)
            .all(|seg| !SIDE_WRITE_PREFIXES.iter().any(|p| seg == *p || seg.starts_with(&format!("{p} "))))
}

pub fn is_side_refusal(d: &Denial) -> bool {
    d.reason == SIDE_REASON
}

/// What Claude is told when a side chat's tool call is refused.
pub fn refusal_message(tool: &str) -> String {
    format!(
        "Dossier refused this {tool} call: this is a read-only side chat about another thread's work. Read and search \
         as needed, then answer in text; don't edit files, change the worktree or leave plan mode."
    )
}

/// The thread's side chats that are still open, newest first.
pub fn open_side_chats(c: &Connection, thread_id: &str) -> AppResult<Vec<String>> {
    let mut st = c.prepare("SELECT id FROM agents_threads WHERE side_of_thread_id = ?1 AND archived = 0 ORDER BY created_at DESC, rowid DESC")?;
    let v = st.query_map([thread_id], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?;
    Ok(v)
}

/// The side chat the thread page shows: its newest open one.
pub fn open_side_chat(c: &Connection, thread_id: &str) -> AppResult<Option<String>> {
    Ok(open_side_chats(c, thread_id)?.into_iter().next())
}

/// Whether the thread is a side chat (its mode is fixed to Plan).
pub fn is_side_chat(c: &Connection, thread_id: &str) -> AppResult<bool> {
    Ok(c
        .query_row("SELECT side_of_thread_id IS NOT NULL FROM agents_threads WHERE id = ?1", params![thread_id], |r| r.get::<_, bool>(0))
        .optional()?
        .unwrap_or(false))
}

/// "Side · <first line of the question>".
pub fn side_title(question: &str) -> String {
    let t = format!("Side · {}", derive_title(question));
    t.chars().take(thread_title::MAX_TITLE_CHARS).collect()
}

/// The side chat's thread row, in the parent's worktree on the parent's branch.
pub fn side_row(parent: &Thread, question: &str) -> NewThread {
    NewThread {
        id: uuid::Uuid::new_v4().to_string(),
        repo_id: parent.repo_id,
        title: side_title(question),
        branch: parent.branch.clone(),
        worktree_path: parent.worktree_path.clone(),
        base_ref: parent.base_ref.clone(),
        session_id: uuid::Uuid::new_v4().to_string(),
        model: parent.model,
        permission_mode: SIDE_MODE.to_string(),
        title_source: thread_title::SOURCE_USER,
        effort: parent.effort.clone(),
        images: Vec::new(),
        lineage: Lineage { side_of_thread_id: Some(parent.id.clone()), fork_session_id: Some(parent.session_id.clone()), ..Default::default() },
    }
}

/// `/side <question>` on a thread: start a new side chat. Earlier side chats
/// of the thread are archived first; one still answering refuses.
#[tauri::command]
#[specta::specta]
pub async fn agents_side_start(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String, question: String) -> AppResult<Thread> {
    start_side(&agents.app, &state.db, &agents.supervisor, thread_id, question).await
}

pub async fn start_side(app: &AppHandle, db: &Db, sup: &Supervisor, thread_id: String, question: String) -> AppResult<Thread> {
    check_prompt(&question)?;
    let tid = thread_id.clone();
    let (parent, started, open) = db
        .call(move |c| {
            let parent = store::get_thread(c, &tid)?;
            let started = store::session_started(c, &tid)?;
            let mut open = Vec::new();
            for id in open_side_chats(c, &tid)? {
                let busy = active_runs(c, Scope::Thread(&id))? > 0;
                open.push((id, busy));
            }
            Ok((parent, started, open))
        })
        .await?;
    if parent.archived {
        return Err(AppError::invalid("unarchive the thread first"));
    }
    if parent.side_of_thread_id.is_some() {
        return Err(AppError::invalid("ask a side question from the main thread"));
    }
    if !started {
        return Err(AppError::invalid("this thread has no Claude conversation yet; send it a message first"));
    }
    if open.iter().any(|(id, busy)| *busy || sup.live_run(id).is_some()) {
        return Err(AppError::Conflict("the open side chat is still answering; wait for it or close it first".into()));
    }
    for (id, _) in open {
        lifecycle::archive_side_chat(app, db, id).await?;
    }
    let thread = lifecycle::create_thread(app, db, side_row(&parent, &question), question).await?;
    sup.enqueue();
    Ok(thread)
}

/// The side chat panel closed: stop the side chat if it is answering, drop
/// anything waiting, and archive it.
#[tauri::command]
#[specta::specta]
pub async fn agents_side_close(state: State<'_, AppState>, agents: State<'_, AgentsState>, side_thread_id: String) -> AppResult<()> {
    let tid = side_thread_id.clone();
    let side = state.db.call(move |c| store::get_thread(c, &tid)).await?;
    if side.side_of_thread_id.is_none() {
        return Err(AppError::invalid("that thread is not a side chat"));
    }
    if side.archived {
        return Ok(());
    }
    close_side(&agents.app, &state.db, &agents.supervisor, side_thread_id).await
}

/// Stop a side chat if it is answering (archived in the background once it
/// has stopped), else drop anything waiting and archive it now.
pub async fn close_side(app: &AppHandle, db: &Db, sup: &Supervisor, side_thread_id: String) -> AppResult<()> {
    let (app, db, sup) = (app.clone(), db.clone(), sup.clone());
    if sup.send(&side_thread_id, DriverMsg::Stop) {
        // The process takes a few seconds to wind down; archive once it has.
        tauri::async_runtime::spawn(async move {
            let deadline = tokio::time::Instant::now() + CLOSE_WAIT;
            while sup.live_run(&side_thread_id).is_some() && tokio::time::Instant::now() < deadline {
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            if let Err(e) = archive_side(&app, &db, &side_thread_id).await {
                log::warn!("agents: closing side chat {side_thread_id} failed: {e}");
            }
        });
        return Ok(());
    }
    archive_side(&app, &db, &side_thread_id).await
}

/// The thread was archived (or merged): its open side chats close too, so
/// none is left hidden and holding the worktree.
pub async fn parent_archived(app: &AppHandle, db: &Db, thread_id: &str) {
    let tid = thread_id.to_string();
    let ids = match db.call(move |c| open_side_chats(c, &tid)).await {
        Ok(ids) => ids,
        Err(e) => {
            log::warn!("agents: listing side chats of {thread_id} failed: {e}");
            return;
        }
    };
    let Some(sup) = app.try_state::<AgentsState>().map(|s| s.supervisor.clone()) else { return };
    for id in ids {
        if let Err(e) = close_side(app, db, &sup, id.clone()).await {
            log::warn!("agents: closing side chat {id} of {thread_id} failed: {e}");
        }
    }
}

async fn archive_side(app: &AppHandle, db: &Db, side_thread_id: &str) -> AppResult<()> {
    let tid = side_thread_id.to_string();
    let waiting = db.call(move |c| active_runs(c, Scope::Thread(&tid))).await?;
    if waiting > 0 {
        lifecycle::cancel_pending(app, db, side_thread_id.to_string()).await?;
    }
    lifecycle::archive_side_chat(app, db, side_thread_id.to_string()).await
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::modules::agents::lifecycle::create_sync;
    use crate::modules::agents::testkit;

    fn roots() -> Roots {
        Roots::new(Path::new("/Users/x/worktrees/repo-slug"), Path::new("/Users/x/repo"), Path::new("/Users/x"))
    }

    #[test]
    fn a_side_chat_only_reads() {
        let r = roots();
        let cwd = r.worktree.clone();
        let d = |tool: &str, input: Value| decide(tool, &input, &r, &cwd);
        assert_eq!(d("Read", json!({ "file_path": "/Users/x/worktrees/repo-slug/src/a.rs" })), Decision::Allow);
        assert_eq!(d("Grep", json!({ "pattern": "fn main" })), Decision::Allow);
        assert_eq!(d("Bash", json!({ "command": "git log --oneline -5" })), Decision::Allow);
        assert_eq!(d("Bash", json!({ "command": "rg todo | wc -l" })), Decision::Allow);
        assert_eq!(d("AskUserQuestion", json!({})), Decision::Ask);
        for (tool, input) in [
            ("Edit", json!({ "file_path": "/Users/x/worktrees/repo-slug/src/a.rs", "old_string": "a", "new_string": "b" })),
            ("Write", json!({ "file_path": "src/new.rs", "content": "x" })),
            ("ExitPlanMode", json!({ "plan": "do it" })),
            ("Bash", json!({ "command": "git commit -m wip" })),
            ("Bash", json!({ "command": "ls && touch x" })),
            ("Bash", json!({ "command": "cargo test" })),
            ("Bash", json!({ "command": "find . -name '*.tmp' -delete" })),
            ("Bash", json!({ "command": "git branch -D old" })),
            ("Bash", json!({ "command": "sort -o notes.txt notes.txt" })),
            ("mcp__dossier__request_help", json!({})),
        ] {
            match d(tool, input) {
                Decision::Deny(denial) => assert!(is_side_refusal(&denial), "{tool} refused as a side chat"),
                other => panic!("{tool} should be refused, got {other:?}"),
            }
        }
        match d("Read", json!({ "file_path": "/etc/hosts" })) {
            Decision::Deny(denial) => assert!(!is_side_refusal(&denial), "the path guard's own refusal keeps its message"),
            other => panic!("expected the path guard to refuse, got {other:?}"),
        }
        assert!(refusal_message("Edit").contains("read-only side chat"));
    }

    #[test]
    fn side_chats_are_recorded_against_their_thread_and_left_out_of_lists() {
        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo_and_thread(c)?;
            let parent = store::get_thread(c, "t1")?;
            let row = side_row(&parent, "why is the test flaky?\nmore");
            let side_id = row.id.clone();
            let (side, _) = create_sync(c, &row, "why is the test flaky?")?;
            assert_eq!(side.side_of_thread_id.as_deref(), Some("t1"));
            assert_eq!((side.worktree_path.as_str(), side.branch.as_str()), (parent.worktree_path.as_str(), parent.branch.as_str()));
            assert_eq!(side.permission_mode, "plan");
            assert_eq!(side.title, "Side · why is the test flaky?");
            assert_eq!(super::super::fork::pending_source(c, &side_id)?.as_deref(), Some(parent.session_id.as_str()));
            assert!(is_side_chat(c, &side_id)? && !is_side_chat(c, "t1")? && !is_side_chat(c, "nope")?);
            assert_eq!(open_side_chat(c, "t1")?.as_deref(), Some(side_id.as_str()));
            assert_eq!(open_side_chat(c, &side_id)?, None);

            let listed: Vec<String> = crate::modules::agents::threads::list_threads(c, true)?.into_iter().map(|t| t.id).collect();
            assert_eq!(listed, vec!["t1".to_string()], "the thread list leaves side chats out");
            let running: Vec<String> = crate::modules::agents::queries::running_threads(c, 50)?.into_iter().map(|t| t.id).collect();
            assert!(!running.contains(&side_id), "queued side chats stay out of the running list");

            c.execute("UPDATE agents_threads SET archived = 1 WHERE id = ?1", [&side_id])?;
            assert_eq!(open_side_chat(c, "t1")?, None, "closing the panel archives the side chat");
            Ok(())
        })
        .unwrap();
    }
}
