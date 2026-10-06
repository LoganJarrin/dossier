//! Thread commands: create a task (thread + worktree + first run), follow-ups,
//! stop, archive, listing and the thread page's view.

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;
use crate::core::AppState;

use super::auto_pull::{self, StartPoint};
use super::branches;
use super::composer::attachments::{self, AttachmentInput};
use super::driver::{DriverMsg, UserInput};
use super::help::model::HelpRequest;
use super::lifecycle::{self, NewThread};
use super::merge_store::{self, MergeInfo};
use super::model::{thread_from_row, PermissionRequest, QueueStatus, Run, Thread, NOT_SIDE_SQL, THREAD_SELECT};
use super::queries;
use super::repo_lifecycle;
use super::routing::ModelChoice;
use super::state::PERMISSION_MODES;
use super::store;
use super::supervisor::Supervisor;
use super::thread_title;
use super::worktrees;
use super::AgentsState;

const MAX_PROMPT: usize = 60_000;

/// First non-empty line of the prompt, trimmed to a title.
pub fn derive_title(prompt: &str) -> String {
    let line = prompt.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("Untitled task");
    let line = line.trim_start_matches(|c: char| c == '#' || c == '-' || c == '*' || c == ' ');
    let mut t: String = line.chars().take(72).collect();
    if line.chars().count() > 72 {
        t.push('…');
    }
    t
}

pub(super) fn check_prompt(p: &str) -> AppResult<()> {
    if p.trim().is_empty() {
        return Err(AppError::invalid("write what the agent should do first"));
    }
    if p.len() > MAX_PROMPT {
        return Err(AppError::invalid("the prompt is too long (60k characters max)"));
    }
    Ok(())
}

fn check_enum(label: &str, v: &str, allowed: &[&str]) -> AppResult<()> {
    if allowed.contains(&v) { Ok(()) } else { Err(AppError::invalid(format!("{label} must be one of {}", allowed.join(", ")))) }
}

/// The `--effort` levels the composer offers.
pub const EFFORTS: &[&str] = &["low", "medium", "high", "max"];
/// What a patch sends to go back to the CLI's own default effort.
pub const EFFORT_DEFAULT: &str = "default";

/// A stored effort: None for the CLI default, else one of `EFFORTS`.
pub(super) fn check_effort(v: Option<&str>) -> AppResult<Option<String>> {
    match v.map(str::trim) {
        None | Some("") => Ok(None),
        Some(EFFORT_DEFAULT) => Ok(None),
        Some(e) => check_enum("effort", e, EFFORTS).map(|_| Some(e.to_string())),
    }
}

#[derive(Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StartInput {
    pub repo_id: i64,
    pub prompt: String,
    pub model: ModelChoice,
    pub permission_mode: String,
    /// Existing worktree path to reuse; omit to create a new one.
    pub worktree_path: Option<String>,
    pub title: Option<String>,
    /// `--effort` for the thread's runs; omit for the CLI default.
    #[serde(default)]
    pub effort: Option<String>,
    /// Images and files for the first prompt, written into the new worktree.
    #[serde(default)]
    pub attachments: Vec<AttachmentInput>,
    /// The branch a new worktree starts from (`main`, `feature/x`,
    /// `origin/x`); omit for the repo's default branch, where auto-pull
    /// applies. Ignored when `worktree_path` reuses a worktree.
    #[serde(default)]
    pub base_ref: Option<String>,
}

#[tauri::command]
#[specta::specta]
pub async fn agents_thread_start(state: State<'_, AppState>, agents: State<'_, AgentsState>, input: StartInput) -> AppResult<Thread> {
    start_thread(&agents.app, &state.db, &agents.supervisor, input).await
}

/// Create a thread (and its worktree) and queue its first run. Shared by the
/// command and by automations, so both go through the same queue.
pub async fn start_thread(app: &AppHandle, db: &Db, supervisor: &Supervisor, input: StartInput) -> AppResult<Thread> {
    check_prompt(&input.prompt)?;
    check_enum("permission mode", &input.permission_mode, PERMISSION_MODES)?;
    let effort = check_effort(input.effort.as_deref())?;
    // Checked before a worktree is made, written into it once it exists.
    let checked = attachments::check(&input.attachments)?;
    let repo_id = input.repo_id;
    let repo = db.call(move |c| store::get_repo(c, repo_id)).await?;
    if !repo.enabled {
        return Err(AppError::invalid(format!("{} is disabled in Settings", repo.name)));
    }
    let named = input.title.map(|t| t.trim().chars().take(thread_title::MAX_TITLE_CHARS).collect::<String>()).filter(|t| !t.is_empty());
    let title_source = if named.is_some() { thread_title::SOURCE_USER } else { thread_title::SOURCE_PROMPT };
    let title = named.unwrap_or_else(|| derive_title(&input.prompt));
    let thread_id = uuid::Uuid::new_v4().to_string();
    let suffix: String = thread_id.chars().take(4).collect();
    let (worktree_path, branch, base_ref) = match input.worktree_path.filter(|p| !p.trim().is_empty()) {
        Some(p) => {
            let wts = worktrees::list_for_repo(&repo).await?;
            let wt = wts.iter().find(|w| w.path == p).ok_or_else(|| AppError::invalid("that worktree does not belong to this repo"))?;
            if wt.is_main {
                return Err(AppError::invalid("agents never work in the main checkout; pick or create a worktree"));
            }
            (p, wt.branch.clone().unwrap_or_else(|| "HEAD".into()), repo.default_branch.clone())
        }
        None => {
            let start = start_point(db, &repo, input.base_ref.as_deref()).await?;
            let slug = worktrees::unique_slug(&title, &suffix);
            let (path, branch) = worktrees::create(&repo, &slug, &start.git_ref).await?;
            (path.to_string_lossy().to_string(), branch, start.name)
        }
    };
    let staged = attachments::stage_checked(std::path::Path::new(&worktree_path), checked).await?;
    let prompt = attachments::with_file_list(&input.prompt, &staged.files);
    check_prompt(&prompt)?;
    let images = staged.images;
    let new = NewThread {
        id: thread_id,
        repo_id,
        title,
        branch,
        worktree_path,
        base_ref,
        session_id: uuid::Uuid::new_v4().to_string(),
        model: input.model,
        permission_mode: input.permission_mode,
        title_source,
        effort,
        images,
        lineage: Default::default(),
    };
    let thread = lifecycle::create_thread(app, db, new, prompt).await?;
    supervisor.enqueue();
    Ok(thread)
}

/// Where a new worktree starts: the branch the owner picked (checked to be
/// one of the repo's), or the default branch, auto-pulled first when the
/// repo has that on.
async fn start_point(db: &Db, repo: &super::model::Repo, picked: Option<&str>) -> AppResult<StartPoint> {
    let picked = picked.map(str::trim).filter(|b| !b.is_empty() && *b != repo.default_branch);
    if let Some(name) = picked {
        let b = branches::resolve(repo, name).await?;
        return Ok(StartPoint { git_ref: b.full_ref(), name: b.name });
    }
    let repo_id = repo.id;
    let auto_pull = db.call(move |c| Ok(repo_lifecycle::get(c, repo_id)?.auto_pull)).await?;
    if !auto_pull {
        return Ok(StartPoint::local(&repo.default_branch));
    }
    Ok(auto_pull::prepare(super::repos::repo_dir(repo), &repo.name, &repo.default_branch).await)
}

/// Follow-up: delivered to the live process when one exists, otherwise a new
/// run that resumes the session. The thread composer goes through
/// `permission_answers::agents_thread_reply`, which answers a waiting prompt first.
#[tauri::command]
#[specta::specta]
pub async fn agents_thread_send(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String, prompt: String) -> AppResult<Thread> {
    send_follow_up(&agents.app, &state.db, &agents.supervisor, thread_id, prompt).await
}

/// The follow-up behind `agents_thread_send`, shared with automations.
pub async fn send_follow_up(app: &AppHandle, db: &Db, supervisor: &Supervisor, thread_id: String, prompt: String) -> AppResult<Thread> {
    send_follow_up_with(app, db, supervisor, thread_id, UserInput::text(prompt)).await
}

/// `send_follow_up` for a turn that may carry image attachments (the composer).
pub async fn send_follow_up_with(app: &AppHandle, db: &Db, supervisor: &Supervisor, thread_id: String, input: UserInput) -> AppResult<Thread> {
    check_prompt(&input.text)?;
    let tid = thread_id.clone();
    let thread = db.call(move |c| store::get_thread(c, &tid)).await?;
    if thread.archived {
        return Err(AppError::invalid("unarchive the thread first"));
    }
    if !std::path::Path::new(&thread.worktree_path).is_dir() {
        // Worktree cleanup (or the owner) removed it; the branch is still there.
        let repo_id = thread.repo_id;
        let repo = db.call(move |c| store::get_repo(c, repo_id)).await?;
        worktrees::restore(&repo, &thread.worktree_path, &thread.branch).await?;
    }
    if supervisor.live_run(&thread_id).is_some() && supervisor.send(&thread_id, DriverMsg::User(input.clone())) {
        return Ok(thread);
    }
    let thread = lifecycle::queue_follow_up(app, db, thread_id, input.text, input.images).await?;
    supervisor.enqueue();
    Ok(thread)
}

#[tauri::command]
#[specta::specta]
pub async fn agents_thread_stop(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String) -> AppResult<()> {
    if agents.supervisor.send(&thread_id, DriverMsg::Stop) {
        return Ok(());
    }
    lifecycle::cancel_pending(&agents.app, &state.db, thread_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_thread_archive(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String, archived: bool) -> AppResult<()> {
    if archived && agents.supervisor.live_run(&thread_id).is_some() {
        return Err(AppError::Conflict("stop the agent before archiving".into()));
    }
    lifecycle::set_archived(&agents.app, &state.db, thread_id, archived).await
}

/// What the owner may change on a thread from its page; a field left out
/// stays as it is.
#[derive(Default, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ThreadPatch {
    pub model: Option<ModelChoice>,
    /// How the thread asks for permission.
    pub mode: Option<String>,
    /// The owner's rename: trimmed, 1–120 characters. An AI title never
    /// replaces it afterwards (only "Regenerate title" does).
    pub title: Option<String>,
    /// Pinned threads list first; pinning again keeps the original pin time.
    pub pinned: Option<bool>,
    /// Reasoning effort from the next run: low, medium, high or max;
    /// "default" goes back to the CLI's own.
    pub effort: Option<String>,
}

fn found(rows: usize) -> AppResult<()> {
    if rows == 0 { Err(AppError::not_found("thread")) } else { Ok(()) }
}

fn update_thread(c: &Connection, thread_id: &str, patch: &ThreadPatch) -> AppResult<Thread> {
    if let Some(mode) = &patch.mode {
        check_enum("permission mode", mode, PERMISSION_MODES)?;
        if super::side::is_side_chat(c, thread_id)? {
            return Err(AppError::invalid("a side chat always runs in Plan mode"));
        }
    }
    let title = patch.title.as_deref().map(thread_title::check_rename).transpose()?;
    let effort = patch.effort.as_deref().map(|e| check_effort(Some(e))).transpose()?;
    // Renaming and pinning aren't activity, so they leave `updated_at` (list order) alone.
    if let Some(title) = &title {
        found(c.execute("UPDATE agents_threads SET title = ?2, title_source = ?3 WHERE id = ?1", params![thread_id, title, thread_title::SOURCE_USER])?)?;
    }
    match patch.pinned {
        Some(true) => found(c.execute("UPDATE agents_threads SET pinned_at = COALESCE(pinned_at, ?2) WHERE id = ?1", params![thread_id, now_rfc3339()])?)?,
        Some(false) => found(c.execute("UPDATE agents_threads SET pinned_at = NULL WHERE id = ?1", [thread_id])?)?,
        None => {}
    }
    if let Some(effort) = &effort {
        found(c.execute("UPDATE agents_threads SET effort = ?2 WHERE id = ?1", params![thread_id, effort])?)?;
    }
    if patch.model.is_some() || patch.mode.is_some() {
        found(c.execute(
            "UPDATE agents_threads SET model = COALESCE(?2, model), permission_mode = COALESCE(?3, permission_mode), updated_at = ?4 WHERE id = ?1",
            params![thread_id, patch.model, patch.mode, now_rfc3339()],
        )?)?;
    }
    store::get_thread(c, thread_id)
}

/// Every thread for the lists (side chats left out): pinned first, then most recently active.
pub(super) fn list_threads(c: &Connection, include_archived: bool) -> AppResult<Vec<Thread>> {
    let sql = format!("{THREAD_SELECT} WHERE (?1 = 1 OR t.archived = 0) AND {NOT_SIDE_SQL} ORDER BY t.pinned_at IS NULL, t.updated_at DESC LIMIT 500");
    let mut st = c.prepare(&sql)?;
    let v = st.query_map([include_archived as i64], thread_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

/// Change a thread's model or permission mode (either applies from the next
/// run), rename it, or pin it.
#[tauri::command]
#[specta::specta]
pub async fn agents_thread_update(state: State<'_, AppState>, thread_id: String, patch: ThreadPatch) -> AppResult<Thread> {
    state.db.call(move |c| update_thread(c, &thread_id, &patch)).await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_threads_list(state: State<'_, AppState>, include_archived: Option<bool>) -> AppResult<Vec<Thread>> {
    let arch = include_archived.unwrap_or(false);
    state.db.call(move |c| list_threads(c, arch)).await
}

/// Everything the thread page shows, read together.
#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ThreadView {
    pub thread: Thread,
    /// Oldest first.
    pub runs: Vec<Run>,
    pub pending_permissions: Vec<PermissionRequest>,
    pub merge: Option<MergeInfo>,
    /// Newest first.
    pub help: Vec<HelpRequest>,
    /// Title of the thread this one was forked from (for "Forked from …").
    pub forked_from_title: Option<String>,
    /// Title of the thread a side chat asks about.
    pub side_of_title: Option<String>,
    /// The thread's open side chat, shown in the side panel.
    pub side_thread_id: Option<String>,
    /// The rewind "Undo rewind" would undo, while no run started since.
    pub rewind_undo: Option<super::rewind::RewindInfo>,
}

fn load_view(c: &Connection, thread_id: &str) -> AppResult<ThreadView> {
    let thread = store::get_thread(c, thread_id)?;
    let title = |id: &Option<String>| -> AppResult<Option<String>> { id.as_deref().map(|id| super::fork::title_of(c, id)).transpose().map(Option::flatten) };
    Ok(ThreadView {
        forked_from_title: title(&thread.forked_from_thread_id)?,
        side_of_title: title(&thread.side_of_thread_id)?,
        side_thread_id: super::side::open_side_chat(c, thread_id)?,
        rewind_undo: super::rewind::undo_info(c, thread_id)?,
        thread,
        runs: queries::thread_runs(c, thread_id)?,
        pending_permissions: lifecycle::pending_permissions(c, thread_id)?,
        merge: merge_store::get_merge(c, thread_id)?,
        help: super::help::store::list_for_thread(c, thread_id)?,
    })
}

/// The thread page in one read.
#[tauri::command]
#[specta::specta]
pub async fn agents_thread_view(state: State<'_, AppState>, thread_id: String) -> AppResult<ThreadView> {
    state
        .db
        .read(move |c| {
            // One snapshot, so runs, permissions and help requests agree.
            let tx = c.unchecked_transaction()?;
            load_view(&tx, &thread_id)
        })
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_queue_status(state: State<'_, AppState>, agents: State<'_, AgentsState>) -> AppResult<QueueStatus> {
    let held = agents.supervisor.held_for_memory();
    let held_usage = agents.supervisor.held_for_usage();
    state
        .db
        .read(move |c| {
            let counts = super::queries::run_counts(c)?;
            Ok(QueueStatus {
                needs_you: counts.needs_you,
                working: counts.working,
                queued: counts.queued,
                held_for_memory: held,
                held_for_usage: held_usage,
                paused: counts.paused,
                help_pending: super::help::store::pending_count(c)?,
            })
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::agents::state::{RunState, ThreadState};
    use crate::modules::agents::testkit;

    #[test]
    fn title_from_first_line() {
        assert_eq!(derive_title("\n\n# Fix login\nmore"), "Fix login");
        assert_eq!(derive_title("   "), "Untitled task");
        let long = "x".repeat(100);
        assert!(derive_title(&long).ends_with('…'));
    }

    fn help_row(c: &Connection, thread_id: &str, key: &str) -> AppResult<i64> {
        c.execute(
            "INSERT INTO agents_help_requests(thread_id, run_id, action, reason, details, params_json, dedupe_key, status, auto_approved, created_at)
             VALUES (?1, 0, 'question', 'why', '', '{}', ?2, 'pending', 0, '2026-01-01T00:00:00.000Z')",
            params![thread_id, key],
        )?;
        Ok(c.last_insert_rowid())
    }

    #[test]
    fn a_thread_view_holds_only_that_threads_rows() {
        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo_and_thread(c)?;
            testkit::Thread { id: "t2", worktree: "/tmp/wt2", ..Default::default() }.insert(c)?;
            let fresh = load_view(c, "t1")?;
            assert_eq!(fresh.thread.state, ThreadState::Idle);
            assert!(fresh.runs.is_empty() && fresh.pending_permissions.is_empty() && fresh.help.is_empty() && fresh.merge.is_none());

            let first = lifecycle::queue_run(c, "t1", "one")?.run_id;
            for s in [RunState::Starting, RunState::Working, RunState::Done] {
                lifecycle::transition_sync(c, first, s, None)?;
            }
            let second = lifecycle::queue_run(c, "t1", "two")?.run_id;
            lifecycle::transition_sync(c, second, RunState::Starting, None)?;
            lifecycle::transition_sync(c, second, RunState::Working, None)?;
            lifecycle::ask_sync(c, second, "req-1", "Bash", "{}", None, None)?;
            merge_store::set_pr(c, "t1", 4, "https://github.com/o/r/pull/4")?;
            let older = help_row(c, "t1", "a")?;
            let newer = help_row(c, "t1", "b")?;

            let other = lifecycle::queue_run(c, "t2", "other")?.run_id;
            lifecycle::transition_sync(c, other, RunState::Starting, None)?;
            lifecycle::transition_sync(c, other, RunState::Working, None)?;
            lifecycle::ask_sync(c, other, "req-2", "Bash", "{}", None, None)?;
            help_row(c, "t2", "a")?;

            let v = load_view(c, "t1")?;
            assert_eq!(v.thread.state, ThreadState::NeedsYou);
            assert_eq!(v.runs.iter().map(|r| r.id).collect::<Vec<_>>(), vec![first, second]);
            assert_eq!(v.pending_permissions.iter().map(|p| p.request_id.as_str()).collect::<Vec<_>>(), vec!["req-1"]);
            assert_eq!(v.merge.and_then(|m| m.pr_number), Some(4));
            assert_eq!(v.help.iter().map(|h| h.id).collect::<Vec<_>>(), vec![newer, older]);

            let t2 = load_view(c, "t2")?;
            assert_eq!((t2.runs.len(), t2.pending_permissions.len(), t2.help.len()), (1, 1, 1));
            assert!(t2.merge.is_none());
            assert!(matches!(load_view(c, "nope"), Err(AppError::NotFound(_))));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn a_patch_changes_only_the_fields_it_names() {
        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo_and_thread(c)?;
            let before = store::get_thread(c, "t1")?;
            assert_eq!((before.model, before.permission_mode.as_str()), (ModelChoice::Opus, "acceptEdits"));
            c.execute("UPDATE agents_threads SET updated_at = 'then' WHERE id = 't1'", [])?;

            let t = update_thread(c, "t1", &ThreadPatch { model: Some(ModelChoice::Fable), ..Default::default() })?;
            assert_eq!((t.model, t.permission_mode.as_str()), (ModelChoice::Fable, "acceptEdits"));
            assert_ne!(t.updated_at, "then");
            let t = update_thread(c, "t1", &ThreadPatch { mode: Some("plan".into()), ..Default::default() })?;
            assert_eq!((t.model, t.permission_mode.as_str()), (ModelChoice::Fable, "plan"));
            let t = update_thread(c, "t1", &ThreadPatch { model: Some(ModelChoice::Auto), mode: Some("manual".into()), ..Default::default() })?;
            assert_eq!((t.model, t.permission_mode.as_str()), (ModelChoice::Auto, "manual"));

            c.execute("UPDATE agents_threads SET updated_at = 'then' WHERE id = 't1'", [])?;
            assert_eq!(update_thread(c, "t1", &ThreadPatch::default())?.updated_at, "then", "an empty patch writes nothing");
            let bad = ThreadPatch { model: Some(ModelChoice::Opus), mode: Some("yolo".into()), ..Default::default() };
            assert!(matches!(update_thread(c, "t1", &bad), Err(AppError::Invalid(_))));
            assert_eq!(store::get_thread(c, "t1")?.model, ModelChoice::Auto, "a refused patch changes nothing");
            assert!(matches!(update_thread(c, "nope", &ThreadPatch { model: Some(ModelChoice::Opus), ..Default::default() }), Err(AppError::NotFound(_))));
            assert!(matches!(update_thread(c, "nope", &ThreadPatch::default()), Err(AppError::NotFound(_))));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn pinned_threads_list_first_and_keep_their_place() {
        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo_and_thread(c)?;
            testkit::Thread { id: "t2", worktree: "/tmp/wt2", ..Default::default() }.insert(c)?;
            testkit::Thread { id: "t3", worktree: "/tmp/wt3", ..Default::default() }.insert(c)?;
            for (id, at) in [("t1", "2026-01-01"), ("t2", "2026-01-02"), ("t3", "2026-01-03")] {
                c.execute("UPDATE agents_threads SET updated_at = ?2 WHERE id = ?1", params![id, at])?;
            }
            let ids = |c: &Connection| -> AppResult<Vec<String>> { Ok(list_threads(c, false)?.into_iter().map(|t| t.id).collect()) };
            assert_eq!(ids(c)?, ["t3", "t2", "t1"]);

            let t = update_thread(c, "t1", &ThreadPatch { pinned: Some(true), ..Default::default() })?;
            let at = t.pinned_at.clone().expect("pinned");
            assert_eq!(t.updated_at, "2026-01-01", "pinning keeps the thread's activity time");
            assert_eq!(ids(c)?, ["t1", "t3", "t2"]);
            assert_eq!(update_thread(c, "t1", &ThreadPatch { pinned: Some(true), ..Default::default() })?.pinned_at, Some(at), "pinning twice keeps the first pin time");
            update_thread(c, "t2", &ThreadPatch { pinned: Some(true), ..Default::default() })?;
            assert_eq!(ids(c)?, ["t2", "t1", "t3"], "pinned threads among themselves stay newest first");

            assert_eq!(update_thread(c, "t1", &ThreadPatch { pinned: Some(false), ..Default::default() })?.pinned_at, None);
            assert_eq!(ids(c)?, ["t2", "t3", "t1"]);
            assert!(matches!(update_thread(c, "nope", &ThreadPatch { pinned: Some(false), ..Default::default() }), Err(AppError::NotFound(_))));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn effort_is_one_of_the_levels_or_the_default() {
        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo_and_thread(c)?;
            assert_eq!(store::get_thread(c, "t1")?.effort, None);
            let t = update_thread(c, "t1", &ThreadPatch { effort: Some("high".into()), ..Default::default() })?;
            assert_eq!(t.effort.as_deref(), Some("high"));
            assert_eq!(update_thread(c, "t1", &ThreadPatch::default())?.effort.as_deref(), Some("high"), "a patch without effort keeps it");
            assert!(matches!(update_thread(c, "t1", &ThreadPatch { effort: Some("ultra".into()), ..Default::default() }), Err(AppError::Invalid(_))));
            assert_eq!(update_thread(c, "t1", &ThreadPatch { effort: Some(EFFORT_DEFAULT.into()), ..Default::default() })?.effort, None);
            assert!(matches!(update_thread(c, "nope", &ThreadPatch { effort: Some("low".into()), ..Default::default() }), Err(AppError::NotFound(_))));
            Ok(())
        })
        .unwrap();
        assert_eq!(check_effort(None).unwrap(), None);
        assert_eq!(check_effort(Some(" max ")).unwrap().as_deref(), Some("max"));
    }

    #[test]
    fn a_rename_marks_the_title_as_the_owners() {
        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo_and_thread(c)?;
            assert_eq!(store::get_thread(c, "t1")?.title_source, thread_title::SOURCE_PROMPT);
            c.execute("UPDATE agents_threads SET updated_at = 'then' WHERE id = 't1'", [])?;
            let t = update_thread(c, "t1", &ThreadPatch { title: Some("  Login fix  ".into()), ..Default::default() })?;
            assert_eq!((t.title.as_str(), t.title_source.as_str()), ("Login fix", thread_title::SOURCE_USER));
            assert_eq!(t.updated_at, "then", "a rename keeps the thread's place in the list");
            assert!(matches!(update_thread(c, "t1", &ThreadPatch { title: Some(" ".into()), ..Default::default() }), Err(AppError::Invalid(_))));
            let bad = ThreadPatch { title: Some("x".repeat(121)), mode: Some("plan".into()), ..Default::default() };
            assert!(matches!(update_thread(c, "t1", &bad), Err(AppError::Invalid(_))));
            assert_eq!(store::get_thread(c, "t1")?.permission_mode, "acceptEdits", "a refused rename changes nothing");
            assert!(matches!(update_thread(c, "nope", &ThreadPatch { title: Some("x".into()), ..Default::default() }), Err(AppError::NotFound(_))));
            Ok(())
        })
        .unwrap();
    }
}
