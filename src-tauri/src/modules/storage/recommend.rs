//! Findings → recommendations (pure). Each rule collects the findings of its
//! kind that qualify today; a path inside another qualifying path is left to
//! the outer item so nothing is counted twice.

use std::collections::BTreeMap;

use super::kinds::{never_touch, LARGE_FILE_KIND};
use super::model::{Action, Finding, Recommendation, Tier};
use super::rules::{Ctx, Rule, RULES};
use super::{script, tools};

/// Items smaller than this are not worth a row.
pub const MIN_REC_BYTES: u64 = 50 * 1000 * 1000;
/// At most this many large files are listed.
const MAX_LARGE_FILES: usize = 30;

/// `child` is strictly inside `parent` (component-wise).
pub fn is_inside(child: &str, parent: &str) -> bool {
    child.len() > parent.len() && child.starts_with(parent) && child.as_bytes()[parent.len()] == b'/'
}

fn parent_of(path: &str) -> &str {
    path.rsplit_once('/').map(|(p, _)| p).unwrap_or("")
}

/// The findings a rule selects before de-duplication.
fn candidates<'a>(rule: &Rule, findings: &'a [Finding], ctx: &Ctx) -> Vec<&'a Finding> {
    let mut v: Vec<&Finding> =
        findings.iter().filter(|f| f.kind == rule.kind && (rule.qualifies)(f, ctx)).collect();
    if rule.keep_newest > 0 {
        // Keep the newest N per parent folder (iOS and watchOS separately).
        let mut by_parent: BTreeMap<&str, Vec<&Finding>> = BTreeMap::new();
        for f in v {
            by_parent.entry(parent_of(&f.path)).or_default().push(f);
        }
        v = by_parent
            .into_values()
            .flat_map(|mut group| {
                group.sort_by(|a, b| b.newest.cmp(&a.newest));
                group.into_iter().skip(rule.keep_newest)
            })
            .collect();
    }
    if rule.kind == LARGE_FILE_KIND {
        // A large file is listed only when no other finding already covers it.
        v.retain(|f| !findings.iter().any(|o| o.kind != LARGE_FILE_KIND && is_inside(&f.path, &o.path)));
        v.sort_by(|a, b| b.bytes.cmp(&a.bytes));
        v.truncate(MAX_LARGE_FILES);
    }
    v
}

fn in_never_touch(path: &str, home: &str) -> bool {
    never_touch().any(|r| {
        let root = format!("{home}/{r}");
        path == root || is_inside(path, &root)
    })
}

/// A recommendation and the findings behind it (for the script and actions).
pub struct Built<'a> {
    pub rec: Recommendation,
    pub findings: Vec<&'a Finding>,
    pub lines: Vec<String>,
}

/// Every recommendation for these findings, Safe first, then by size.
pub fn build<'a>(findings: &'a [Finding], ctx: &Ctx, home: &str, stamp: &str) -> Vec<Built<'a>> {
    let picked: Vec<(&Rule, Vec<&Finding>)> = RULES
        .iter()
        .map(|r| {
            let mut c = candidates(r, findings, ctx);
            c.retain(|f| !in_never_touch(&f.path, home));
            (r, c)
        })
        .collect();
    let all_paths: Vec<&str> = picked.iter().flat_map(|(_, v)| v.iter().map(|f| f.path.as_str())).collect();
    let mut out: Vec<Built> = picked
        .into_iter()
        .filter_map(|(rule, mut fs)| {
            fs.retain(|f| !all_paths.iter().any(|p| is_inside(&f.path, p)));
            fs.sort_by(|a, b| b.bytes.cmp(&a.bytes));
            let bytes: u64 = fs.iter().map(|f| f.bytes).sum();
            if fs.is_empty() || bytes < MIN_REC_BYTES {
                return None;
            }
            let lines = script::lines_for(rule, &fs, home);
            let manual_paths: Vec<String> =
                fs.iter().filter(|f| tools::is_manual(&f.path, home)).map(|f| f.path.clone()).collect();
            // An item made only of hand-cleaned paths is not runnable at all.
            let action = if manual_paths.len() == fs.len() { Action::Manual } else { rule.action() };
            let rec = Recommendation {
                id: rule.id.to_string(),
                tier: rule.tier,
                category: rule.category,
                title: rule.title.to_string(),
                paths: fs.iter().map(|f| f.path.clone()).collect(),
                bytes,
                partial: rule.partial,
                why: rule.why.to_string(),
                when: rule.when.to_string(),
                command: script::command_for(&lines, stamp),
                action,
                manual_paths,
                last_used: fs.iter().filter_map(|f| f.project_newest.or(f.newest)).max(),
            };
            Some(Built { rec, findings: fs, lines })
        })
        .collect();
    out.sort_by(|a, b| tier_rank(a.rec.tier).cmp(&tier_rank(b.rec.tier)).then(b.rec.bytes.cmp(&a.rec.bytes)));
    out
}

fn tier_rank(t: Tier) -> u8 {
    match t {
        Tier::Safe => 0,
        Tier::Review => 1,
    }
}

#[cfg(test)]
#[path = "recommend_tests.rs"]
mod tests;
