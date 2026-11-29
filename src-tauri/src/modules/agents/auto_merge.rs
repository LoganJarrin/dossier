//! "Merge when checks pass": a per-thread toggle (off by default, stored in
//! `agents_thread_github`). On each PR watch pass (`pr_watch::after_refresh`)
//! a thread with it on is merged through the same head-pinned merge as the
//! Merge button (`pr::merge_thread`, `--match-head-commit`) once the PR is
//! open and not a draft, its checks pass (a PR with no checks yet waits: just
//! after a push GitHub may not have registered them), GitHub reports it
//! mergeable, the review decision allows it (approved, or no review
//! required), the agent is idle, and the worktree is clean and at the PR's
//! head commit (the merge removes the worktree, so nothing unpushed may be
//! in it). A merge that fails for good (not a conflict such as a moved head
//! or a busy agent, and not the network) turns the toggle off with the reason.

use std::path::Path;

use tauri::{AppHandle, Manager, State};

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::net::is_network_error;
use crate::core::AppState;

use super::ci::{CiState, Target};
use super::gh;
use super::git::git;
use super::github_store::{self, ThreadGithub};
use super::lifecycle;
use super::merge_store;
use super::pr;
use super::pr_watch::PrSnapshot;
use super::queries;
use super::AgentsState;

/// Everything the decision looks at, gathered first so it stays pure.
#[derive(Debug, Clone)]
pub struct Facts<'a> {
    /// OPEN, CLOSED or MERGED.
    pub pr_state: &'a str,
    pub draft: bool,
    pub ci: CiState,
    /// MERGEABLE, CONFLICTING or UNKNOWN.
    pub mergeable: &'a str,
    /// None when no review is required.
    pub review_decision: Option<&'a str>,
    pub idle: bool,
    pub clean: bool,
    /// The worktree's HEAD is the PR's head commit.
    pub at_head: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    Merge,
    Wait(&'static str),
}

pub fn decide(f: &Facts) -> Decision {
    use Decision::{Merge, Wait};
    if f.pr_state != "OPEN" {
        return Wait("the pull request is not open");
    }
    if f.draft {
        return Wait("the pull request is a draft");
    }
    match f.ci {
        CiState::Pass => {}
        CiState::Fail => return Wait("checks are failing"),
        CiState::Pending => return Wait("checks are still running"),
        CiState::None => return Wait("no checks have reported yet"),
    }
    match f.mergeable {
        "MERGEABLE" => {}
        "CONFLICTING" => return Wait("the pull request has conflicts"),
        _ => return Wait("GitHub is still working out whether it can merge"),
    }
    match f.review_decision {
        None | Some("APPROVED") => {}
        Some("CHANGES_REQUESTED") => return Wait("a reviewer requested changes"),
        Some(_) => return Wait("the pull request still needs an approving review"),
    }
    if !f.idle {
        return Wait("the agent is busy");
    }
    if !f.clean {
        return Wait("the worktree has uncommitted changes");
    }
    if !f.at_head {
        return Wait("the worktree's commits are not the pull request's head; push first");
    }
    Merge
}

/// A merge refusal worth retrying on the next pass: the agent got busy,
/// checks moved, the head changed, or the network dropped.
fn is_transient(e: &AppError) -> bool {
    matches!(e, AppError::Conflict(_)) || is_network_error(&e.to_string())
}

/// Consider merging one thread's PR now. Never errors: a wait is logged at
/// debug level, a failed merge turns the toggle off with the reason.
pub async fn consider(app: &AppHandle, db: &Db, t: &Target, snap: &PrSnapshot) {
    let Some(agents) = app.try_state::<AgentsState>() else { return };
    let id = t.thread_id.clone();
    let ci = match db.call(move |c| merge_store::get_merge(c, &id)).await {
        Ok(m) => m.map(|m| m.ci_state).unwrap_or(CiState::None),
        Err(e) => return log::warn!("agents: auto-merge for {} could not read CI: {e}", t.thread_id),
    };
    let idle = !queries::is_busy(&agents.supervisor, db, &t.thread_id).await.unwrap_or(true);
    let dir = Path::new(&t.worktree);
    let clean = dir.is_dir() && git(dir, &["status", "--porcelain"]).await.is_ok_and(|s| s.trim().is_empty());
    let head = super::checkpoints::head(dir).await;
    let facts = Facts {
        pr_state: &snap.state,
        draft: snap.is_draft,
        ci,
        mergeable: &snap.mergeable,
        review_decision: snap.review_decision.as_deref(),
        idle,
        clean,
        at_head: !snap.head_oid.is_empty() && head.as_deref() == Some(snap.head_oid.as_str()),
    };
    match decide(&facts) {
        Decision::Wait(why) => log::debug!("agents: auto-merge for {} waits: {why}", t.thread_id),
        Decision::Merge => match pr::merge_thread(db, &agents, &t.thread_id).await {
            Ok(out) => log::info!("agents: auto-merged #{} for thread {}", out.number, t.thread_id),
            Err(e) if is_transient(&e) => log::info!("agents: auto-merge for {} waits: {e}", t.thread_id),
            Err(e) => {
                let why = format!("Auto-merge stopped: {e}");
                log::warn!("agents: {why} ({})", t.thread_id);
                let (id, w) = (t.thread_id.clone(), why.clone());
                if let Err(e) = db.call(move |c| github_store::stop_auto_merge(c, &id, &w)).await {
                    log::warn!("agents: could not record the auto-merge stop: {e}");
                }
                lifecycle::touched(app, db, &t.thread_id).await;
            }
        },
    }
}

/// The thread's GitHub links and auto-merge state, for the Review header.
#[tauri::command]
#[specta::specta]
pub async fn agents_thread_github_get(state: State<'_, AppState>, thread_id: String) -> AppResult<ThreadGithub> {
    gh::check_thread_id(&thread_id)?;
    state.db.call(move |c| github_store::get(c, &thread_id)).await
}

/// Turn "Merge when checks pass" on or off. Turning it on needs an open PR.
#[tauri::command]
#[specta::specta]
pub async fn agents_auto_merge_set(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String, on: bool) -> AppResult<ThreadGithub> {
    gh::check_thread_id(&thread_id)?;
    let id = thread_id.clone();
    let out = state
        .db
        .call(move |c| {
            if on {
                let open = merge_store::get_merge(c, &id)?.is_some_and(|m| m.pr_state == "open" && m.pr_number.is_some());
                if !open {
                    return Err(AppError::invalid("open a pull request first"));
                }
            }
            github_store::set_auto_merge(c, &id, on)?;
            github_store::get(c, &id)
        })
        .await?;
    lifecycle::touched(&agents.app, &state.db, &thread_id).await;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready() -> Facts<'static> {
        Facts { pr_state: "OPEN", draft: false, ci: CiState::Pass, mergeable: "MERGEABLE", review_decision: None, idle: true, clean: true, at_head: true }
    }

    #[test]
    fn merges_only_when_everything_allows() {
        assert_eq!(decide(&ready()), Decision::Merge);
        assert_eq!(decide(&Facts { review_decision: Some("APPROVED"), ..ready() }), Decision::Merge);
        let waits = [
            Facts { pr_state: "MERGED", ..ready() },
            Facts { draft: true, ..ready() },
            Facts { ci: CiState::Fail, ..ready() },
            Facts { ci: CiState::Pending, ..ready() },
            Facts { ci: CiState::None, ..ready() },
            Facts { mergeable: "CONFLICTING", ..ready() },
            Facts { mergeable: "UNKNOWN", ..ready() },
            Facts { review_decision: Some("REVIEW_REQUIRED"), ..ready() },
            Facts { review_decision: Some("CHANGES_REQUESTED"), ..ready() },
            Facts { idle: false, ..ready() },
            Facts { clean: false, ..ready() },
            Facts { at_head: false, ..ready() },
        ];
        for f in waits {
            assert!(matches!(decide(&f), Decision::Wait(_)), "{f:?}");
        }
    }

    #[test]
    fn only_lasting_failures_stop_auto_merge() {
        assert!(is_transient(&AppError::Conflict("checks are still running".into())));
        assert!(!is_transient(&AppError::External("gh pr merge failed: Pull request is not mergeable".into())));
    }

    #[test]
    fn no_checks_waits_with_a_reason() {
        assert_eq!(decide(&Facts { ci: CiState::None, ..ready() }), Decision::Wait("no checks have reported yet"));
    }
}
