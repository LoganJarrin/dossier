//! The message the Dependabot check sends to a repository's long-lived
//! thread: what is open on GitHub (fenced, as data) and what to do about it.
//! Pure, so it is tested.

use super::model::{DepAlert, DepPr, RepoReport};
use crate::modules::agents::compose::{plural, Fence};

pub(super) const FENCE: Fence = Fence::new("GITHUB DATA");
/// At most this many PRs and alerts each are listed; the rest are counted.
pub const MAX_LISTED: usize = 30;

const SOURCE: &str = "GitHub (pull request titles, advisory summaries)";

const STEPS: &str = "What to do:
1. Review each Dependabot bump listed above: read the dependency's changelog or release notes when you can, and \
decide whether the update is safe for this repository.
2. Reproduce each update on this thread's branch rather than checking out the Dependabot branch: change the version \
in the manifest, regenerate the lockfile with the repository's own package manager, and install.
3. Fix any breakage the update causes (types, renamed APIs, failing tests or lint), following this repository's \
rules about what you may run. Commit the bumps and fixes on this thread's branch with clear messages.
4. For a security alert with no open pull request, update the package to at least the first patched version, or \
explain why that is not possible yet.
5. Do not push, deploy, merge or close pull requests, and do not comment on GitHub; the owner reviews this branch in \
Review and closes the Dependabot pull requests that it supersedes.
Finish with a short list: each bump or alert, what you did, and anything you could not resolve.";

const PNPM_NOTE: &str = "This repository uses pnpm. Dependabot's lockfiles drop the `pnpm.overrides` block, so never \
copy a lockfile from a Dependabot branch. Land each bump by editing package.json and regenerating pnpm-lock.yaml with \
`pnpm install`, then check that the overrides in package.json are still honoured in the new lockfile.";

fn pr_line(p: &DepPr) -> String {
    let mergeable = match p.mergeable.as_str() {
        "conflicting" => "has conflicts",
        "mergeable" => "mergeable",
        _ => "mergeability unknown",
    };
    format!("- #{} {} (checks: {}, {mergeable}) {}", p.number, p.title, p.checks, p.url)
}

fn alert_line(a: &DepAlert) -> String {
    let fixed = a.patched.as_deref().map(|v| format!(" Fixed in {v}.")).unwrap_or_default();
    let ghsa = a.ghsa.as_deref().map(|g| format!(" {g}")).unwrap_or_default();
    format!(
        "- #{} {} · {} {} ({}): {}.{fixed}{ghsa} {}",
        a.number,
        a.severity,
        a.ecosystem,
        a.package,
        a.manifest,
        a.summary.trim_end_matches('.'),
        a.url
    )
}

/// "Dependabot: 2 pull requests and 1 security alert in notes-app"
pub fn header(report: &RepoReport, repo_name: &str) -> String {
    let parts: Vec<String> = [
        (report.prs.len(), "pull request", "pull requests"),
        (report.alerts.len(), "security alert", "security alerts"),
    ]
    .iter()
    .filter(|(n, _, _)| *n > 0)
    .map(|(n, one, many)| plural(*n, one, many))
    .collect();
    format!("Dependabot: {} in {repo_name}", parts.join(" and "))
}

fn listed<T>(out: &mut Vec<String>, title: &str, items: &[T], line: fn(&T) -> String) {
    if items.is_empty() {
        return;
    }
    out.push(format!("{title}:"));
    out.extend(items.iter().take(MAX_LISTED).map(line));
    if items.len() > MAX_LISTED {
        out.push(format!("…and {} more on GitHub.", items.len() - MAX_LISTED));
    }
}

/// The whole message. `checked_at` is a 12-hour local time like "Tue, Oct 20 at 4:30 PM".
pub fn compose(report: &RepoReport, repo_name: &str, checked_at: &str, pnpm: bool) -> String {
    let mut facts = Vec::new();
    listed(&mut facts, "Open Dependabot pull requests", &report.prs, pr_line);
    listed(&mut facts, "Open Dependabot security alerts", &report.alerts, alert_line);
    let mut out = vec![
        header(report, repo_name),
        format!("GitHub repository {} · checked {checked_at}", report.repo),
        String::new(),
        FENCE.wrap(&facts.join("\n")),
    ];
    out.push(String::new());
    out.push(FENCE.note(SOURCE, "what changed"));
    out.push(String::new());
    out.push(STEPS.to_string());
    if pnpm {
        out.push(String::new());
        out.push(PNPM_NOTE.to_string());
    }
    out.join("\n")
}

#[cfg(test)]
#[path = "message_tests.rs"]
mod tests;
