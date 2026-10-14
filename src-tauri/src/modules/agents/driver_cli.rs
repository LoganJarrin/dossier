//! Locating the claude binary and building its command line for a run.

use std::path::PathBuf;

use crate::core::error::{AppError, AppResult};

use super::model::Thread;

/// Environment variables that would make Claude Code skip hooks (safe mode,
/// bare mode), and so the path guard. They are removed from every run.
pub const HOOK_DISABLING_ENV: &[&str] = &["CLAUDE_CODE_SAFE_MODE", "CLAUDE_CODE_SIMPLE"];

/// Locate the claude binary: explicit setting, then PATH, then common install dirs.
pub fn resolve_claude(override_path: Option<&str>) -> AppResult<PathBuf> {
    if let Some(p) = override_path.filter(|p| !p.trim().is_empty()) {
        let p = super::repos::expand_home(p.trim());
        return if p.is_file() { Ok(p) } else { Err(AppError::invalid(format!("claude not found at {}", p.display()))) };
    }
    crate::core::proc::find("claude").ok_or_else(|| AppError::External("the claude CLI was not found; set its path in Settings → Repositories & agents".into()))
}

/// The flags that differ per run besides the thread itself.
pub struct RunFlags<'a> {
    pub model: &'a str,
    pub resume: bool,
    pub max_budget: Option<f64>,
    pub system_prompt: &'a str,
    /// The path guard's `--settings` JSON (`path_hook::settings_json`).
    pub settings: &'a str,
    /// The help requests MCP server (`path_hook::mcp_config_json`).
    pub mcp_config: &'a str,
    /// A fork's or side chat's first launch: the session to copy, as an id
    /// or a transcript path (`fork::session_ref`). Ignored when `resume`.
    pub fork_from: Option<&'a str>,
}

/// The permission mode a run starts in: side chats are always read-only.
pub fn launch_mode(thread: &Thread) -> &str {
    if thread.side_of_thread_id.is_some() { SIDE_MODE } else { &thread.permission_mode }
}

/// Side chats run in Plan mode, whatever the thread row says.
pub const SIDE_MODE: &str = "plan";

/// Tools a side chat never gets, on top of Plan mode and its permission
/// policy: edits, and the help tool (pre-allowed for normal runs).
pub const SIDE_DISALLOWED: &[&str] = &["Edit", "Write", "MultiEdit", "NotebookEdit", super::help::mcp::QUALIFIED_TOOL];

/// No `--add-dir` is ever passed: a run sees only its worktree. `--mcp-config`
/// takes several values, so it is always followed by another flag.
///
/// Session flags: a started session resumes (`--resume <own>`); a fork or
/// side chat that hasn't started copies its source's history into a new
/// session (`--resume <source> --fork-session --session-id <own>`; the CLI
/// accepts `--session-id` with `--resume` only alongside `--fork-session`);
/// anything else starts fresh (`--session-id <own>`).
pub fn build_args(thread: &Thread, f: &RunFlags) -> Vec<String> {
    let mut a: Vec<String> = [
        "-p", "--output-format", "stream-json", "--input-format", "stream-json", "--verbose",
        "--permission-mode", launch_mode(thread), "--permission-prompt-tool", "stdio",
        "--model", f.model, "--append-system-prompt", f.system_prompt, "--settings", f.settings,
        // Only Dossier's own per-run servers: never the owner's user-level
        // MCP servers (which could include Dossier's own control API).
        "--mcp-config", f.mcp_config, "--strict-mcp-config",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if thread.side_of_thread_id.is_some() {
        a.push("--disallowedTools".into());
        a.extend(SIDE_DISALLOWED.iter().map(|s| s.to_string()));
    }
    if thread.forked_from_thread_id.is_some() {
        // The copied session recorded the source's system prompt (its
        // worktree in the path rule); render this thread's own every time.
        a.extend(["--system-prompt-snapshot".into(), "off".into()]);
    }
    match (f.resume, f.fork_from) {
        (true, _) => a.extend(["--resume".into(), thread.session_id.clone()]),
        (false, Some(source)) => {
            a.extend(["--resume".into(), source.to_string(), "--fork-session".into(), "--session-id".into(), thread.session_id.clone()])
        }
        (false, None) => a.extend(["--session-id".into(), thread.session_id.clone()]),
    }
    if let Some(e) = thread.effort.as_deref() {
        a.extend(["--effort".into(), e.to_string()]);
    }
    if let Some(b) = f.max_budget.filter(|b| *b > 0.0) {
        a.extend(["--max-budget-usd".into(), format!("{b:.2}")]);
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_switch_between_session_and_resume() {
        let mut thread = Thread {
            id: "t".into(), repo_id: 1, repo_name: "r".into(), title: "T".into(), branch: "b".into(),
            worktree_path: "/tmp/wt".into(), base_ref: "main".into(), session_id: "sid".into(), model: crate::modules::agents::routing::ModelChoice::Opus,
            permission_mode: "acceptEdits".into(), state: crate::modules::agents::state::ThreadState::Queued, created_at: String::new(),
            updated_at: String::new(), archived: false, last_run_id: None, total_cost_usd: 0.0, title_source: "prompt".into(), pinned_at: None,
            effort: None, new_session_next: false, forked_from_thread_id: None, forked_from_run_id: None, side_of_thread_id: None,
            settled_at: None, settle_reason: None, snoozed_until: None, woke_at: None,
        };
        fn flags<'a>(model: &'a str, resume: bool, max_budget: Option<f64>, settings: &'a str) -> RunFlags<'a> {
            RunFlags { model, resume, max_budget, system_prompt: "rules", settings, mcp_config: "{\"mcpServers\":{}}", fork_from: None }
        }
        let a = build_args(&thread, &flags("claude-opus-5-5", false, None, "{\"hooks\":{}}"));
        assert!(a.windows(2).any(|w| w == ["--model", "claude-opus-5-5"]));
        assert!(a.windows(2).any(|w| w == ["--session-id", "sid"]));
        assert!(a.windows(2).any(|w| w == ["--settings", "{\"hooks\":{}}"]));
        assert!(!a.iter().any(|x| x == "--resume" || x == "--add-dir"));
        assert!(a.windows(3).any(|w| w[0] == "--mcp-config" && w[1] == "{\"mcpServers\":{}}" && w[2].starts_with("--")));
        assert!(a.windows(3).any(|w| w[0] == "--mcp-config" && w[2] == "--strict-mcp-config"), "agents see only Dossier's MCP servers");
        let b = build_args(&thread, &flags("claude-fable-5-1", true, Some(2.5), "{}"));
        assert!(b.windows(2).any(|w| w == ["--model", "claude-fable-5-1"]));
        assert!(b.windows(2).any(|w| w == ["--resume", "sid"]));
        assert!(b.windows(2).any(|w| w == ["--max-budget-usd", "2.50"]));
        assert!(b.windows(2).any(|w| w == ["--permission-prompt-tool", "stdio"]));
        assert!(b.windows(2).any(|w| w == ["--append-system-prompt", "rules"]));
        assert!(!b.iter().any(|x| x == "--effort"), "no effort set leaves the CLI default");
        thread.effort = Some("max".into());
        let c = build_args(&thread, &flags("claude-opus-5-5", true, None, "{}"));
        assert!(c.windows(2).any(|w| w == ["--effort", "max"]));
        assert!(!c.iter().any(|x| x == "--disallowedTools" || x == "--system-prompt-snapshot" || x == "--fork-session"), "a plain thread is unchanged");
    }

    fn thread() -> Thread {
        Thread {
            id: "t".into(), repo_id: 1, repo_name: "r".into(), title: "T".into(), branch: "b".into(),
            worktree_path: "/tmp/wt".into(), base_ref: "main".into(), session_id: "own".into(), model: crate::modules::agents::routing::ModelChoice::Opus,
            permission_mode: "acceptEdits".into(), state: crate::modules::agents::state::ThreadState::Queued, created_at: String::new(),
            updated_at: String::new(), archived: false, last_run_id: None, total_cost_usd: 0.0, title_source: "prompt".into(), pinned_at: None,
            effort: None, new_session_next: false, forked_from_thread_id: None, forked_from_run_id: None, side_of_thread_id: None,
            settled_at: None, settle_reason: None, snoozed_until: None, woke_at: None,
        }
    }

    fn fork_flags(resume: bool, fork_from: Option<&str>) -> RunFlags<'_> {
        RunFlags { model: "claude-opus-5-5", resume, max_budget: None, system_prompt: "rules", settings: "{}", mcp_config: "{}", fork_from }
    }

    fn mode_of(a: &[String]) -> &str {
        a.windows(2).find(|w| w[0] == "--permission-mode").map(|w| w[1].as_str()).unwrap_or("")
    }

    #[test]
    fn a_fork_resumes_its_source_into_a_new_session() {
        let mut t = thread();
        t.forked_from_thread_id = Some("src".into());
        let a = build_args(&t, &fork_flags(false, Some("/home/.claude/projects/-wt/src-session.jsonl")));
        assert!(a.windows(4).any(|w| w == ["--resume", "/home/.claude/projects/-wt/src-session.jsonl", "--fork-session", "--session-id"]));
        assert!(a.windows(2).any(|w| w == ["--session-id", "own"]));
        assert_eq!(a.iter().filter(|x| *x == "--resume").count(), 1);
        assert_eq!(mode_of(&a), "acceptEdits", "a fork keeps its own permission mode");
        assert!(a.windows(2).any(|w| w == ["--system-prompt-snapshot", "off"]), "a fork renders its own path rule, not the source's recorded one");
        assert!(!a.iter().any(|x| x == "--disallowedTools"));

        let b = build_args(&t, &fork_flags(true, Some("ignored")));
        assert!(b.windows(2).any(|w| w == ["--resume", "own"]), "once started, a fork resumes its own session");
        assert!(!b.iter().any(|x| x == "--fork-session" || x == "--session-id" || x == "ignored"));

        let c = build_args(&t, &fork_flags(false, None));
        assert!(c.windows(2).any(|w| w == ["--session-id", "own"]));
        assert!(!c.iter().any(|x| x == "--fork-session" || x == "--resume"));
    }

    #[test]
    fn a_side_chat_forks_its_threads_session_in_plan_mode() {
        let mut t = thread();
        t.side_of_thread_id = Some("parent".into());
        t.permission_mode = "acceptEdits".into();
        let a = build_args(&t, &fork_flags(false, Some("parent-session")));
        assert!(a.windows(5).any(|w| w == ["--resume", "parent-session", "--fork-session", "--session-id", "own"]));
        assert_eq!(mode_of(&a), "plan");
        let i = a.iter().position(|x| x == "--disallowedTools").expect("side chats disallow edits");
        assert_eq!(&a[i + 1..i + 1 + SIDE_DISALLOWED.len()], SIDE_DISALLOWED);
        assert!(a[i + 1 + SIDE_DISALLOWED.len()].starts_with("--"), "the variadic list ends at the next flag");
        assert!(!a.iter().any(|x| x == "--system-prompt-snapshot"));
        let b = build_args(&t, &fork_flags(true, None));
        assert_eq!(mode_of(&b), "plan", "follow-ups in a side chat stay read-only");
        assert!(b.windows(2).any(|w| w == ["--resume", "own"]));
        assert_eq!(launch_mode(&thread()), "acceptEdits");
    }

    #[test]
    fn resolve_claude_rejects_missing_override() {
        assert!(resolve_claude(Some("/definitely/not/here/claude")).is_err());
    }
}
