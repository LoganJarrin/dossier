//! Typed rows the agents commands return, plus rusqlite row mappers.

use rusqlite::Row;
use serde::{Deserialize, Serialize};

use super::routing::ModelChoice;
use super::state::{RunState, ThreadState};

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Repo {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub remote: Option<String>,
    pub default_branch: String,
    pub rules: String,
    pub setup_script: String,
    pub enabled: bool,
    pub remote_control: bool,
    pub created_at: String,
}

pub const REPO_COLS: &str =
    "id, name, path, remote, default_branch, rules, setup_script, enabled, remote_control, created_at";

pub fn repo_from_row(r: &Row) -> rusqlite::Result<Repo> {
    Ok(Repo {
        id: r.get(0)?,
        name: r.get(1)?,
        path: r.get(2)?,
        remote: r.get(3)?,
        default_branch: r.get(4)?,
        rules: r.get(5)?,
        setup_script: r.get(6)?,
        enabled: r.get::<_, i64>(7)? != 0,
        remote_control: r.get::<_, i64>(8)? != 0,
        created_at: r.get(9)?,
    })
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    pub id: String,
    pub repo_id: i64,
    pub repo_name: String,
    pub title: String,
    pub branch: String,
    pub worktree_path: String,
    pub base_ref: String,
    pub session_id: String,
    pub model: ModelChoice,
    pub permission_mode: String,
    pub state: ThreadState,
    pub created_at: String,
    pub updated_at: String,
    pub archived: bool,
    pub last_run_id: Option<i64>,
    pub total_cost_usd: f64,
    /// Where the title came from: 'prompt' (first prompt line), 'ai' or 'user'.
    pub title_source: String,
    /// When the owner pinned it; pinned threads list first.
    pub pinned_at: Option<String>,
    /// `--effort` for its runs (low / medium / high / max); None is the CLI default.
    pub effort: Option<String>,
    /// `/clear` was sent: the next run starts a new Claude session.
    pub new_session_next: bool,
    /// The thread this one was forked from, and the run it was forked at.
    pub forked_from_thread_id: Option<String>,
    pub forked_from_run_id: Option<i64>,
    /// Set on a side chat (`/side`): the thread it asks about. Side chats run
    /// read-only in that thread's worktree and stay out of the thread lists.
    pub side_of_thread_id: Option<String>,
    /// Settled (done for now): listed under Settled until a new run reopens it.
    pub settled_at: Option<String>,
    /// Why it settled: 'owner', 'idle' (7 days without activity) or 'merged'.
    pub settle_reason: Option<String>,
    /// Snoozed: hidden, notifications muted, until this instant (RFC 3339 UTC).
    pub snoozed_until: Option<String>,
    /// When a snooze ran out; the "woke up" marker shows until the owner opens it.
    pub woke_at: Option<String>,
}

/// Leaves side chats out of a thread list (`t` is `agents_threads`).
pub const NOT_SIDE_SQL: &str = "t.side_of_thread_id IS NULL";

pub const THREAD_SELECT: &str = "SELECT t.id, t.repo_id, r.name, t.title, t.branch, t.worktree_path, t.base_ref,
            t.session_id, t.model, t.permission_mode, t.state, t.created_at, t.updated_at, t.archived,
            (SELECT MAX(id) FROM agents_runs WHERE thread_id = t.id),
            COALESCE((SELECT SUM(cost_usd) FROM agents_runs WHERE thread_id = t.id), 0),
            t.title_source, t.pinned_at, t.effort, t.new_session_next,
            t.forked_from_thread_id, t.forked_from_run_id, t.side_of_thread_id,
            t.settled_at, t.settle_reason, t.snoozed_until, t.woke_at
     FROM agents_threads t JOIN agents_repos r ON r.id = t.repo_id";

pub fn thread_from_row(r: &Row) -> rusqlite::Result<Thread> {
    Ok(Thread {
        id: r.get(0)?,
        repo_id: r.get(1)?,
        repo_name: r.get(2)?,
        title: r.get(3)?,
        branch: r.get(4)?,
        worktree_path: r.get(5)?,
        base_ref: r.get(6)?,
        session_id: r.get(7)?,
        model: r.get(8)?,
        permission_mode: r.get(9)?,
        state: r.get(10)?,
        created_at: r.get(11)?,
        updated_at: r.get(12)?,
        archived: r.get::<_, i64>(13)? != 0,
        last_run_id: r.get(14)?,
        total_cost_usd: r.get(15)?,
        title_source: r.get(16)?,
        pinned_at: r.get(17)?,
        effort: r.get(18)?,
        new_session_next: r.get::<_, i64>(19)? != 0,
        forked_from_thread_id: r.get(20)?,
        forked_from_run_id: r.get(21)?,
        side_of_thread_id: r.get(22)?,
        settled_at: r.get(23)?,
        settle_reason: r.get(24)?,
        snoozed_until: r.get(25)?,
        woke_at: r.get(26)?,
    })
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub id: i64,
    pub thread_id: String,
    pub prompt: String,
    pub state: RunState,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub cost_usd: Option<f64>,
    pub num_turns: Option<i64>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub result_text: Option<String>,
    pub error: Option<String>,
    pub exit_code: Option<i64>,
    pub reviewed: bool,
    pub created_at: String,
    /// CLI model id this run used (`claude-opus-5-5` / `claude-fable-5-1`).
    pub model: Option<String>,
    /// Why routing picked it, e.g. "looks like diagnosis".
    pub model_reason: Option<String>,
    /// Unix seconds when a paused run resumes (a usage limit or a restart).
    pub resume_at: Option<i64>,
    pub pauses: i64,
    /// The owner chose "Run anyway" past the usage hold.
    pub usage_override: bool,
    /// The run started a new Claude session (`/clear`) instead of resuming.
    pub new_session: bool,
    /// Worktree-relative image attachments sent with its prompt.
    pub images: Vec<String>,
    /// Snapshot commit of the worktree when the run started (checkpoints.rs).
    pub start_sha: Option<String>,
    /// Snapshot commit of the worktree when the run ended.
    pub end_sha: Option<String>,
    /// When "Rewind to before this run" (this run or an earlier one) undid it.
    pub rewound_at: Option<String>,
}

pub const RUN_COLS: &str = "id, thread_id, prompt, state, started_at, ended_at, cost_usd, num_turns,
     input_tokens, output_tokens, result_text, error, exit_code, reviewed, created_at,
     model, model_reason, resume_at, pauses, usage_override, new_session, images_json, start_sha, end_sha, rewound_at";

pub fn run_from_row(r: &Row) -> rusqlite::Result<Run> {
    Ok(Run {
        id: r.get(0)?,
        thread_id: r.get(1)?,
        prompt: r.get(2)?,
        state: r.get(3)?,
        started_at: r.get(4)?,
        ended_at: r.get(5)?,
        cost_usd: r.get(6)?,
        num_turns: r.get(7)?,
        input_tokens: r.get(8)?,
        output_tokens: r.get(9)?,
        result_text: r.get(10)?,
        error: r.get(11)?,
        exit_code: r.get(12)?,
        reviewed: r.get::<_, i64>(13)? != 0,
        created_at: r.get(14)?,
        model: r.get(15)?,
        model_reason: r.get(16)?,
        resume_at: r.get(17)?,
        pauses: r.get(18)?,
        usage_override: r.get::<_, i64>(19)? != 0,
        new_session: r.get::<_, i64>(20)? != 0,
        images: serde_json::from_str(&r.get::<_, String>(21)?).unwrap_or_default(),
        start_sha: r.get(22)?,
        end_sha: r.get(23)?,
        rewound_at: r.get(24)?,
    })
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequest {
    pub id: i64,
    pub run_id: i64,
    pub request_id: String,
    pub tool_name: String,
    pub input_json: String,
    pub state: String,
    pub decided_at: Option<String>,
    pub message: Option<String>,
    pub created_at: String,
    /// JSON array of session allow rules; present when "Allow for this session" is offered.
    pub suggestions_json: Option<String>,
    /// The tool call the prompt is about; null on prompts from before it was kept.
    pub tool_use_id: Option<String>,
    /// The description of the subagent (Task/Agent call) that raised the prompt; null for the main agent.
    pub subagent: Option<String>,
}

pub const PERM_COLS: &str =
    "id, run_id, request_id, tool_name, input_json, state, decided_at, message, created_at, suggestions_json, tool_use_id";

pub fn perm_from_row(r: &Row) -> rusqlite::Result<PermissionRequest> {
    Ok(PermissionRequest {
        id: r.get(0)?,
        run_id: r.get(1)?,
        request_id: r.get(2)?,
        tool_name: r.get(3)?,
        input_json: r.get(4)?,
        state: r.get(5)?,
        decided_at: r.get(6)?,
        message: r.get(7)?,
        created_at: r.get(8)?,
        suggestions_json: r.get(9)?,
        tool_use_id: r.get(10)?,
        subagent: None,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub run_id: i64,
    pub files_changed: i64,
    pub insertions: i64,
    pub deletions: i64,
    pub numstat: Vec<NumstatEntry>,
    pub commits: Vec<CommitEntry>,
    pub uncommitted: Vec<String>,
    pub diff_stat: String,
    /// Tool calls the path guard refused during the run (counted from its `guard` events).
    #[serde(default)]
    pub blocked: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct NumstatEntry {
    pub path: String,
    pub insertions: Option<i64>,
    pub deletions: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CommitEntry {
    pub sha: String,
    pub subject: String,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RemoteSession {
    pub id: i64,
    pub source: String,
    pub session_id: String,
    pub repo_id: Option<i64>,
    pub repo_name: Option<String>,
    pub cwd: Option<String>,
    pub branch: Option<String>,
    pub title: Option<String>,
    pub state: String,
    pub last_message: Option<String>,
    pub url: Option<String>,
    pub updated_at: String,
}

pub fn remote_from_row(r: &Row) -> rusqlite::Result<RemoteSession> {
    Ok(RemoteSession {
        id: r.get(0)?,
        source: r.get(1)?,
        session_id: r.get(2)?,
        repo_id: r.get(3)?,
        repo_name: r.get(4)?,
        cwd: r.get(5)?,
        branch: r.get(6)?,
        title: r.get(7)?,
        state: r.get(8)?,
        last_message: r.get(9)?,
        url: r.get(10)?,
        updated_at: r.get(11)?,
    })
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeInfo {
    pub repo_id: i64,
    pub repo_name: String,
    pub path: String,
    pub branch: Option<String>,
    pub head: Option<String>,
    pub is_main: bool,
    pub ahead: i64,
    pub behind: i64,
    pub dirty: bool,
    pub thread_id: Option<String>,
    pub thread_title: Option<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    pub path: String,
    pub old_path: Option<String>,
    pub status: String,
    pub patch: String,
    pub binary: bool,
    pub truncated: bool,
    pub insertions: i64,
    pub deletions: i64,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    pub repo_id: i64,
    pub repo_name: String,
    pub number: i64,
    pub title: String,
    pub state: String,
    pub author: String,
    pub is_draft: bool,
    pub review_decision: Option<String>,
    pub head_ref_name: String,
    pub url: String,
    pub updated_at: String,
    pub mine: bool,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ActivityDay {
    pub day: String,
    pub per_repo: Vec<(String, i64)>,
    pub total: i64,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GitActivity {
    pub days: Vec<ActivityDay>,
    pub total_commits: i64,
    pub insertions: i64,
    pub deletions: i64,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct QueueStatus {
    pub needs_you: i64,
    pub working: i64,
    pub queued: i64,
    pub held_for_memory: bool,
    /// Queued runs wait because of the usage guard.
    pub held_for_usage: bool,
    /// Runs paused by a usage limit or a restart, waiting to resume.
    pub paused: i64,
    /// Help requests waiting for the owner (`help`).
    pub help_pending: i64,
}
