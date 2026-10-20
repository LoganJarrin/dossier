//! The message the CI failures watch sends to a repository's long-lived "CI"
//! thread: what failed (fenced, as data, with capped log tails) and what to
//! do about it. Pure, so it is tested. The repository's own rules (what the
//! agent may run) are already in the agent's system prompt.

use super::model::GroupView;
use crate::modules::agents::compose::{plural, Fence};

pub(super) const FENCE: Fence = Fence::new("CI DATA");
const SOURCE: &str = "GitHub Actions (workflow names, commit titles, branch names and log output)";

const STEPS: &str = "What to do:
1. Find the cause of each failure from the log and the code. Run the failing step locally only where this \
repository's rules allow it.
2. When the cause is in this repository (code, tests, configuration, a workflow file), fix it on this thread's branch \
and commit with a clear message. For a failure on a dependabot/… branch, reproduce that dependency update on this \
thread's branch and fix what it breaks; do not check out or change the Dependabot branch.
3. When the cause is not in the code (a flaky or broken runner, an expired or missing secret, a GitHub or service \
outage, a paid licence an action needs, such as gitleaks-action on organisation repositories), say so plainly, say \
what the owner should do, and stop without changing code.
4. Do not push, merge, re-run or cancel workflows, comment on GitHub, or change repository settings or secrets; the \
owner reviews this branch in Review.
Finish with a short list: each failure, its cause, and what you did or what the owner needs to do.";

/// "CI: 2 failed runs in notes-ios"
pub fn header(runs: usize, repo_name: &str) -> String {
    format!("CI: {} in {repo_name}", plural(runs, "failed run", "failed runs"))
}

fn short_sha(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}

fn group_lines(g: &GroupView) -> Vec<String> {
    let in_a_row = if g.count > 1 { format!(" ({} in a row)", plural(g.count, "failed run", "failed runs")) } else { String::new() };
    let mut out = vec![
        format!("- Workflow “{}” failed on {} ({}) at {}{in_a_row}", g.workflow, g.branch, g.event, g.when),
        format!("  Commit {}: {}", short_sha(&g.sha), g.title.lines().next().unwrap_or("")),
        format!("  {}", g.url),
    ];
    match &g.log {
        Some(log) => {
            out.push("  Tail of the failed steps' log:".into());
            out.push("```".into());
            out.push(log.replace("```", "'''"));
            out.push("```".into());
        }
        None => out.push("  (Log not read; open the link above.)".into()),
    }
    out
}

/// The whole message. `checked_at` is a 12-hour local time like "Tue, Oct 20 at 4:30 PM".
pub fn compose(repo_name: &str, slug: &str, checked_at: &str, groups: &[GroupView]) -> String {
    let runs: usize = groups.iter().map(|g| g.count).sum();
    let facts: Vec<String> = groups.iter().flat_map(group_lines).collect();
    let mut out = vec![
        header(runs, repo_name),
        format!("GitHub repository {slug} · checked {checked_at}"),
        String::new(),
        FENCE.wrap(&facts.join("\n")),
    ];
    out.push(String::new());
    out.push(FENCE.note(SOURCE, "what failed"));
    out.push(String::new());
    out.push(STEPS.to_string());
    out.join("\n")
}

#[cfg(test)]
#[path = "message_tests.rs"]
mod tests;
