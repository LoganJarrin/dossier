//! Fixtures for agents rows, for every module's tests: one place to change
//! when a thread or repo column changes.

use rusqlite::{params, Connection};

use crate::core::error::AppResult;

/// A thread row; override only what a test cares about.
pub struct Thread<'a> {
    pub id: &'a str,
    pub repo_id: i64,
    pub title: &'a str,
    pub branch: &'a str,
    pub worktree: &'a str,
    pub state: &'a str,
    pub archived: bool,
    pub model: &'a str,
    pub permission_mode: &'a str,
}

impl Default for Thread<'_> {
    fn default() -> Self {
        Self { id: "t1", repo_id: 1, title: "T", branch: "dossier/x", worktree: "/tmp/wt", state: "idle", archived: false, model: "opus", permission_mode: "acceptEdits" }
    }
}

impl Thread<'_> {
    pub fn insert(&self, c: &Connection) -> AppResult<()> {
        c.execute(
            "INSERT INTO agents_threads(id, repo_id, title, branch, worktree_path, base_ref, session_id, model, permission_mode, state, archived)
             VALUES (?1, ?2, ?3, ?9, ?4, 'main', 's', ?5, ?6, ?7, ?8)",
            params![self.id, self.repo_id, self.title, self.worktree, self.model, self.permission_mode, self.state, self.archived, self.branch],
        )?;
        Ok(())
    }
}

/// A repo named `name` at `/tmp/<name>`; returns its id.
pub fn repo(c: &Connection, name: &str, remote: Option<&str>) -> AppResult<i64> {
    c.execute("INSERT INTO agents_repos(name, path, remote) VALUES (?1, ?2, ?3)", params![name, format!("/tmp/{name}"), remote])?;
    Ok(c.last_insert_rowid())
}

/// A repo `r` holding thread `t1`, the common starting point.
pub fn repo_and_thread(c: &Connection) -> AppResult<()> {
    repo(c, "r", None)?;
    Thread::default().insert(c)
}

/// One run as the driver stores it, in seq order: shapes copied from real
/// `claude -p --output-format stream-json` output, values made up.
pub const STREAM_RUN: &[(&str, Option<&str>, &str)] = &[
    ("user_input", Some("prompt"), r#"{"text":"Fix the failing test","model":"claude-opus-5-5"}"#),
    ("system", Some("hook_started"), r#"{"type":"system","subtype":"hook_started","hook_id":"h1","hook_name":"SessionStart:startup","session_id":"s1"}"#),
    ("system", Some("hook_response"), r##"{"type":"system","subtype":"hook_response","hook_id":"h1","hook_name":"SessionStart:startup","output":"# Context\n...","session_id":"s1"}"##),
    ("system", Some("init"), r#"{"type":"system","subtype":"init","cwd":"/w/wt","session_id":"s1","tools":["Bash","Read","TodoWrite"],"mcp_servers":[{"name":"dossier","status":"connected"}],"model":"claude-opus-5-5","permissionMode":"acceptEdits","uuid":"u0"}"#),
    ("system", Some("thinking_tokens"), r#"{"type":"system","subtype":"thinking_tokens","estimated_tokens":50,"estimated_tokens_delta":50,"session_id":"s1","uuid":"u1"}"#),
    ("assistant", None, r#"{"type":"assistant","message":{"model":"claude-opus-5-5","id":"msg_1","type":"message","role":"assistant","content":[{"type":"thinking","thinking":"","signature":"c2lnbmF0dXJl"}],"stop_reason":null},"parent_tool_use_id":null,"session_id":"s1","uuid":"u2"}"#),
    ("assistant", None, r#"{"type":"assistant","message":{"model":"claude-opus-5-5","id":"msg_1","type":"message","role":"assistant","content":[{"type":"text","text":"Let me look at the test."}]},"parent_tool_use_id":null,"session_id":"s1","uuid":"u3"}"#),
    ("assistant", None, r#"{"type":"assistant","message":{"model":"claude-opus-5-5","id":"msg_1","type":"message","role":"assistant","content":[{"type":"tool_use","id":"toolu_read","name":"Read","input":{"file_path":"/w/wt/src/a.test.ts"}}]},"parent_tool_use_id":null,"session_id":"s1","uuid":"u4"}"#),
    ("rate_limit_event", None, r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":1760300000,"rateLimitType":"five_hour"},"uuid":"u5","session_id":"s1"}"#),
    ("user", None, r#"{"type":"user","message":{"role":"user","content":[{"tool_use_id":"toolu_read","type":"tool_result","content":"1\timport { a } from './a';\n2\ttest('a', () => {});"}]},"parent_tool_use_id":null,"session_id":"s1","uuid":"u6","timestamp":"2026-10-20T07:45:20.696Z","tool_use_result":{"type":"text","file":{"filePath":"/w/wt/src/a.test.ts","content":"import { a } from './a';\ntest('a', () => {});","numLines":2,"startLine":1,"totalLines":2}},"tool_result_meta":[{"id":"toolu_read","permission_decision":{"decision":"accept","source":"config","reason_type":"mode"}}]}"#),
    ("assistant", None, r#"{"type":"assistant","message":{"id":"msg_2","role":"assistant","content":[{"type":"tool_use","id":"toolu_todo","name":"TodoWrite","input":{"todos":[{"content":"Fix test","status":"in_progress","activeForm":"Fixing test"}]}}]},"parent_tool_use_id":null,"session_id":"s1"}"#),
    ("user", None, r#"{"type":"user","message":{"role":"user","content":[{"tool_use_id":"toolu_todo","type":"tool_result","content":"Todos have been modified successfully."}]},"parent_tool_use_id":null,"session_id":"s1"}"#),
    ("assistant", None, r#"{"type":"assistant","message":{"id":"msg_3","role":"assistant","content":[{"type":"tool_use","id":"toolu_bash","name":"Bash","input":{"command":"cat ~/.zshrc","description":"Read shell config"}}]},"parent_tool_use_id":null,"session_id":"s1"}"#),
    ("guard", Some("blocked"), r#"{"tool":"Bash","target":"~/.zshrc","reason":"outside the worktree","toolUseId":"toolu_bash","message":"..."}"#),
    ("user", None, r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"Blocked by Dossier's path guard","is_error":true,"tool_use_id":"toolu_bash"}]},"parent_tool_use_id":null,"session_id":"s1"}"#),
    ("user_input", Some("follow_up"), r#"{"text":"Also update the docs"}"#),
    ("user", None, r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"Your response above was cut off mid-stream."}]},"parent_tool_use_id":null,"session_id":"s1"}"#),
    ("assistant", None, r#"{"type":"assistant","message":{"id":"msg_4","role":"assistant","content":[{"type":"text","text":"Done: the test passes."}]},"parent_tool_use_id":null,"session_id":"s1"}"#),
    ("result", Some("success"), r#"{"type":"result","subtype":"success","is_error":false,"duration_ms":125000,"duration_api_ms":90000,"num_turns":7,"result":"Done: the test passes.","stop_reason":"end_turn","session_id":"s1","total_cost_usd":1.5,"usage":{"input_tokens":12,"output_tokens":3400}}"#),
];
