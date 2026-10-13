//! The message a rule sends to its thread: a one-line header, each email's
//! extracted facts (fenced as data), and what the agent should do. Pure, so it is tested and
//! also used for the dry run in Settings.

use super::extract::Facts;
use super::matcher::{Item, MAX_ITEMS};
use super::model::AutomationKind;
use crate::modules::agents::compose::{plural, Fence};
use crate::modules::integrations::google::gmail::thread_link;

pub(super) const FENCE: Fence = Fence::new("MAIL DATA");
const SOURCE: &str = "automated notification emails and crash reports";
const OTHER_REPO: &str = "If the code behind a problem lives in a different repository than this one, say which \
repository and stop without editing anything.";

const SENTRY_STEPS: &str = "What to do: for each issue, use the Sentry details above when they are attached (stack trace, \
tags, breadcrumbs), find the cause in this repository's code and reason through how it happens (you cannot run \
the app or reach Sentry yourself). If it is actionable, implement a fix on this thread's branch and commit it. \
Follow the repository rules: never run xcodebuild, simulators or any build or compile step. Do not push, deploy or \
merge; the owner reviews the branch in Review. Finish with a short summary of the root cause and the fix for each \
issue, or say plainly that an issue is not actionable from the code and why.";

const VERCEL_STEPS: &str = "What to do: for each failed deployment, find out why it failed. If the Vercel CLI is \
installed and signed in, you may inspect it read-only with `vercel inspect <deployment-url> --logs` or \
`vercel logs <deployment-url>`; never run `vercel deploy`, `vercel --prod`, `vercel promote` or `vercel rollback`, \
and never change project settings or environment variables. Otherwise reproduce the build error by reading the code, \
the config and the recent commits. Fix the cause on this thread's branch and commit it. Do not push, deploy or merge; \
the owner reviews the branch in Review. Finish with the cause and the fix, or say plainly that it is not actionable \
from the code (for example a Vercel outage or a missing secret) and why.";

const GENERIC_STEPS: &str = "What to do: work out what these emails report about this repository. If something in \
the code needs fixing, fix it on this thread's branch and commit it. Do not push, deploy or merge; the owner reviews \
the branch in Review. Finish with a short summary, or say plainly that nothing here is actionable from the code.";

/// "Sentry: 2 new issues in FitnessApp" / "Vercel: production deployment failed for notes-web".
pub fn header(kind: AutomationKind, rule_name: &str, repo_name: &str, items: &[Item]) -> String {
    let n = items.len();
    match kind {
        AutomationKind::Sentry => format!("Sentry: {} in {repo_name}", plural(n, "new issue", "new issues")),
        AutomationKind::Vercel => match items {
            [one] => match &one.facts {
                Facts::Vercel(v) => format!(
                    "Vercel: {} deployment {} for {}",
                    v.environment.as_deref().unwrap_or("a"),
                    v.state.as_deref().unwrap_or("failed"),
                    v.project.as_deref().unwrap_or(repo_name)
                ),
                _ => "Vercel: 1 deployment failed".to_string(),
            },
            _ => format!("Vercel: {} in {repo_name}", plural(n, "deployment failed", "deployments failed")),
        },
        AutomationKind::Generic => format!("{rule_name}: {} for {repo_name}", plural(n, "new email", "new emails")),
    }
}

/// The notch / notification line: "Sentry · 2 new issues in FitnessApp".
pub fn summary(header: &str) -> String {
    header.replacen(": ", " · ", 1)
}

fn push_field(lines: &mut Vec<String>, label: &str, value: Option<&str>) {
    if let Some(v) = value.filter(|v| !v.is_empty()) {
        lines.push(format!("   {label}: {v}"));
    }
}

fn item_lines(i: usize, item: &Item) -> Vec<String> {
    let m = &item.mail;
    let mut lines = Vec::new();
    match &item.facts {
        Facts::Sentry(s) => {
            let id = s.short_id.as_deref().unwrap_or("Sentry issue");
            lines.push(format!("{i}. {id} · {}", s.title));
            push_field(&mut lines, "Project", s.project.as_deref());
            push_field(&mut lines, "Alert", Some(s.alert.as_str()));
            push_field(&mut lines, "Issue link", s.link.as_deref());
        }
        Facts::Vercel(v) => {
            let what = format!(
                "{} · {} · {}",
                v.project.as_deref().unwrap_or("unknown project"),
                v.environment.as_deref().unwrap_or("unknown environment"),
                v.state.as_deref().unwrap_or("unknown state")
            );
            lines.push(format!("{i}. {what}"));
            push_field(&mut lines, "Branch", v.branch.as_deref());
            push_field(&mut lines, "Commit", v.commit.as_deref());
            push_field(&mut lines, "Deployment", v.deployment_id.as_deref());
            push_field(&mut lines, "Link", v.link.as_deref());
        }
        Facts::Generic => lines.push(format!("{i}. From {}", m.from_addr)),
    }
    lines.push(format!("   Email: \"{}\" ({})", m.subject, m.date));
    push_field(&mut lines, "Preview", Some(m.snippet.as_str()));
    lines.push(format!("   Gmail: {}", thread_link(&m.account, &m.thread_id)));
    push_field(&mut lines, "Sent to this repository because", item.why.as_deref());
    lines
}

fn steps(kind: AutomationKind) -> &'static str {
    match kind {
        AutomationKind::Sentry => SENTRY_STEPS,
        AutomationKind::Vercel => VERCEL_STEPS,
        AutomationKind::Generic => GENERIC_STEPS,
    }
}

/// The full message: header, at most `MAX_ITEMS` emails, then instructions.
pub fn compose(kind: AutomationKind, rule_name: &str, repo_name: &str, items: &[Item]) -> String {
    compose_with(kind, rule_name, repo_name, items, None)
}

/// `compose` plus a section after the emails, such as fetched Sentry details.
pub fn compose_with(kind: AutomationKind, rule_name: &str, repo_name: &str, items: &[Item], details: Option<&str>) -> String {
    let mut facts = Vec::new();
    for (n, item) in items.iter().take(MAX_ITEMS).enumerate() {
        facts.extend(item_lines(n + 1, item));
        facts.push(String::new());
    }
    if items.len() > MAX_ITEMS {
        facts.push(format!("…and {} more like these in Gmail.", items.len() - MAX_ITEMS));
        facts.push(String::new());
    }
    if let Some(d) = details.filter(|d| !d.trim().is_empty()) {
        facts.push(d.to_string());
    }
    let out = [
        header(kind, rule_name, repo_name, items),
        String::new(),
        FENCE.wrap(facts.join("\n").trim_end()),
        String::new(),
        format!("{} {OTHER_REPO}", FENCE.note(SOURCE, "the problem")),
        String::new(),
        steps(kind).to_string(),
    ];
    out.join("\n")
}

#[cfg(test)]
#[path = "message_tests.rs"]
mod tests;
