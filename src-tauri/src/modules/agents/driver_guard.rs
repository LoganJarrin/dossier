//! The driver's side of the path guard and the OS sandbox: registering the
//! run and building its settings and environment before claude starts,
//! answering permission prompts through `policy` (which applies the guard
//! first), and the tripwire that stops a run whose guarded tool ran
//! without the hook.

use tauri::{AppHandle, Manager};
use tauri_specta::Event as _;
use tokio::process::ChildStdin;

use crate::core::error::{AppError, AppResult};
use crate::core::quiet::NotifyKind;

use super::agent_env;
use super::driver::{record, write_line, DriverCtx, Session};
use super::path_guard;
use super::path_hook::{self, Lease};
use super::path_hook_check;
use super::policy::{decide, session_updates, Decision};
use super::queries;
use super::sandbox::{self, SandboxPaths};
use super::lifecycle;
use super::store::NeedsYou;
use super::stream;
use super::AgentsState;

/// The hooks server's port; the supervisor starts runs only after it bound.
fn hooks_port(app: &AppHandle) -> Option<u16> {
    app.try_state::<AgentsState>().and_then(|st| st.hooks.lock().ok().and_then(|h| h.as_ref().map(|i| i.port)))
}

/// What a run needs before claude starts: the guard's lease (keeps the hook
/// token valid), the `--settings` JSON (guard hook + OS sandbox) and the
/// extra environment (`agent_env`).
pub struct Prepared {
    pub lease: Lease,
    pub settings: String,
    /// `--mcp-config` JSON: the help requests server for this run's token.
    pub mcp: String,
    pub env: Vec<(String, String)>,
}

/// Register the run with the guard and build its `--settings` JSON. Refuses
/// to start when the hooks server is down, a settings file disables hooks or
/// loosens the sandbox, or the OS sandbox is missing: runs never go unsandboxed.
pub async fn setup(ctx: &DriverCtx) -> AppResult<Prepared> {
    let port = hooks_port(&ctx.app).ok_or_else(|| {
        AppError::External("Dossier's hooks server is not running, so the path guard cannot protect this run; restart Dossier".into())
    })?;
    if !sandbox::sandbox_exec_present() {
        return Err(AppError::External(sandbox::NO_SANDBOX_EXEC.into()));
    }
    let roots = ctx.roots.clone();
    let paths = tokio::task::spawn_blocking(move || -> Result<SandboxPaths, String> {
        path_hook_check::preflight(&roots.worktree, &roots.home)?;
        let cache_root = agent_env::cache_root(&roots.home);
        agent_env::ensure_cache_root(&cache_root)?;
        Ok(SandboxPaths {
            home_reads: sandbox::existing_home_reads(&roots.home),
            cache_root: path_guard::canonical(&cache_root),
            worktree: roots.worktree,
            origin: roots.origin,
            home: roots.home,
        })
    })
    .await
    .map_err(|e| AppError::Internal(format!("path guard preflight failed: {e}")))?
    .map_err(AppError::External)?;
    let env = agent_env::agent_env(&paths.cache_root);
    let lease = path_hook::register(ctx.run_id, &ctx.thread.id, ctx.roots.clone());
    let settings = path_hook::settings_json(port, &lease.token, &sandbox::sandbox_settings(&paths));
    let mcp = path_hook::mcp_config_json(port, &lease.token);
    Ok(Prepared { lease, settings, mcp, env })
}

/// "Ask before edits" mode.
fn asks_before_edits(mode: &str) -> bool {
    mode == "manual"
}

/// The thread's permission mode at this prompt, so a mode changed mid-run (a
/// plan approved, ⌘⇧A) applies to the next prompt; the mode the run started
/// with when it cannot be read.
async fn current_mode(ctx: &DriverCtx) -> String {
    let tid = ctx.thread.id.clone();
    match ctx.db.read(move |c| queries::thread_permission_mode(c, &tid)).await {
        Ok(mode) => mode,
        Err(e) => {
            log::warn!("agents: reading the permission mode of {} failed, using the run's: {e}", ctx.thread.id);
            ctx.thread.permission_mode.clone()
        }
    }
}

/// Answer a `can_use_tool` prompt: refuse what the guard refuses, allow what
/// `policy` allows, and turn the rest into a "needs you" request.
pub(super) async fn handle_permission(ctx: &DriverCtx, s: &mut Session, stdin: &mut Option<ChildStdin>, req: stream::ControlRequest) {
    let tool = req.tool_name.clone().unwrap_or_default();
    let ask_edits = asks_before_edits(&current_mode(ctx).await);
    let cwd = path_hook::last_cwd(&s.guard_token).unwrap_or_else(|| ctx.roots.worktree.clone());
    let side = ctx.thread.side_of_thread_id.is_some();
    let decision = if side { super::side::decide(&tool, &req.input, &ctx.roots, &cwd) } else { decide(&tool, &req.input, &ctx.roots, &cwd, ask_edits) };
    match decision {
        Decision::Allow => {
            write_line(stdin, &stream::control_allow(&req.request_id, None)).await;
            return;
        }
        Decision::Deny(d) => {
            let message = if side && super::side::is_side_refusal(&d) { super::side::refusal_message(&tool) } else { path_guard::agent_message(&tool, &d, &ctx.roots) };
            write_line(stdin, &stream::control_deny(&req.request_id, &message)).await;
            let id = req.tool_use_id.clone().unwrap_or_default();
            s.blocked += 1;
            record(ctx, s, "guard", Some("blocked"), &path_hook::event_json(&tool, &d, &id, &message)).await;
            return;
        }
        Decision::Ask => {}
    }
    let run_id = ctx.run_id;
    let suggestions = session_updates(&tool, req.permission_suggestions.as_ref()).map(|v| v.to_string());
    if let Err(e) = lifecycle::ask_permission(&ctx.app, &ctx.db, run_id, req.request_id.clone(), tool.clone(), req.input.to_string(), suggestions, req.tool_use_id.clone()).await {
        log::warn!("permission insert failed: {e}");
        write_line(stdin, &stream::control_deny(&req.request_id, "Dossier could not record the request")).await;
        return;
    }
    let _ = NeedsYou { thread_id: ctx.thread.id.clone(), run_id, request_id: req.request_id, tool_name: tool.clone() }.emit(&ctx.app);
    let what = if tool == "AskUserQuestion" { "has a question".to_string() } else { format!("wants to use {tool}") };
    super::settle::notify_thread(&ctx.app, &ctx.db, &ctx.thread.id, NotifyKind::AgentNeedsYou, &format!("Needs you · {}", ctx.thread.title), &what).await;
}

/// A guarded tool returned a result the guard never answered: hooks are not
/// running. Record it and mark the run so the driver stops it.
pub(super) async fn tripwire(ctx: &DriverCtx, s: &mut Session, raw: &str) {
    if s.tripped.is_some() {
        return;
    }
    let token = s.guard_token.clone();
    let Some((tool, id)) = path_hook_check::unguarded(raw, &s.pending, |id| path_hook::was_seen(&token, id)) else { return };
    let message = path_hook_check::tripwire_message(&tool);
    let json = serde_json::json!({ "tool": tool, "toolUseId": id, "message": message }).to_string();
    record(ctx, s, "guard", Some("unguarded"), &json).await;
    super::settle::notify_thread(&ctx.app, &ctx.db, &ctx.thread.id, NotifyKind::AgentUpdate, &format!("Stopped · {}", ctx.thread.title), &message).await;
    s.tripped = Some(message);
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::json;

    use super::*;
    use crate::modules::agents::path_guard::Roots;
    use crate::modules::agents::testkit;

    #[test]
    fn a_mode_changed_during_a_run_applies_to_the_next_prompt() {
        let c = crate::modules::test_conn();
        testkit::repo_and_thread(&c).unwrap();
        let roots = Roots::new(Path::new("/Users/x/worktrees/repo-slug"), Path::new("/Users/x/repo"), Path::new("/Users/x"));
        let cwd = roots.worktree.clone();
        let edit = json!({"file_path": "src/a.rs", "old_string": "a", "new_string": "b"});
        let decision = |c: &rusqlite::Connection| {
            let mode = queries::thread_permission_mode(c, "t1").unwrap();
            decide("Edit", &edit, &roots, &cwd, asks_before_edits(&mode))
        };
        c.execute("UPDATE agents_threads SET permission_mode = 'acceptEdits' WHERE id = 't1'", []).unwrap();
        assert_eq!(decision(&c), Decision::Allow);
        c.execute("UPDATE agents_threads SET permission_mode = 'manual' WHERE id = 't1'", []).unwrap();
        assert_eq!(decision(&c), Decision::Ask, "the next prompt follows the new mode");
        assert!(queries::thread_permission_mode(&c, "missing").is_err(), "an unknown thread falls back to the run's mode");
    }
}
