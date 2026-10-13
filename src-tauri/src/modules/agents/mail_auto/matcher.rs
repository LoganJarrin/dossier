//! Pure planning: which synced emails match which enabled rules, which are
//! duplicates of something already sent, and how the rest collapse into one
//! message per rule and repository.

use std::collections::{BTreeMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use regex::Regex;

use super::extract::{dedupe_key, extract, Facts};
use super::model::{AutomationKind, Rule};
use super::routing::{self, Route, Routing};
use crate::modules::integrations::mail::model::MailRow;
use crate::modules::integrations::mail::senders::{domain_of, domain_under};

/// Emails older than this are never acted on (a first sync can hold days).
pub const MAX_AGE_HOURS: i64 = 48;
/// At most this many emails are listed in one message; the rest are counted.
pub const MAX_ITEMS: usize = 10;

/// A sender pattern (address or domain) covers this From address.
pub fn sender_matches(from_addr: &str, senders: &[String]) -> bool {
    let addr = from_addr.trim().to_ascii_lowercase();
    let domain = domain_of(&addr);
    senders.iter().any(|s| if s.contains('@') { *s == addr } else { !domain.is_empty() && domain_under(&domain, s) })
}

pub fn rule_matches(rule: &Rule, subject_re: Option<&Regex>, m: &MailRow) -> bool {
    let account_ok = rule.account.as_deref().is_none_or(|a| a.eq_ignore_ascii_case(&m.account));
    account_ok && sender_matches(&m.from_addr, &rule.senders) && subject_re.is_none_or(|re| re.is_match(&m.subject))
}

/// One email ready to send.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub mail: MailRow,
    pub facts: Facts,
    pub key: String,
    /// Why this email went to its repository.
    pub why: Option<String>,
}

/// Everything one rule sends to one repository's thread after a sync.
#[derive(Debug, Clone, PartialEq)]
pub struct Batch {
    pub rule: Rule,
    pub repo_id: i64,
    pub items: Vec<Item>,
}

/// An email handled without a message: `duplicate` or `unmapped`.
#[derive(Debug, Clone, PartialEq)]
pub struct Skip {
    pub rule_id: i64,
    pub account: String,
    pub message_id: String,
    pub key: String,
    pub status: &'static str,
    pub subject: String,
}

#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub batches: Vec<Batch>,
    pub skips: Vec<Skip>,
}

/// The repository an email goes to (see `routing::route`).
pub fn repo_for(rule: &Rule, m: &MailRow, facts: &Facts, routing: &Routing) -> Option<Route> {
    let text = format!("{}\n{}\n{}", m.subject, m.snippet, routing.body(&m.id));
    routing::route(rule, facts, &text, &routing.repos)
}

/// Emails a rule would act on whose subject names no project, so their body
/// is worth reading to pick the repository. At most `max`, newest first.
pub fn needs_body(
    rules: &[Rule],
    rows: &[MailRow],
    handled: &HashSet<(i64, String, String)>,
    now: DateTime<Utc>,
    max: usize,
) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for rule in rules.iter().filter(|r| r.enabled && r.kind != AutomationKind::Generic) {
        let re = rule.subject_regex.as_deref().and_then(|r| Regex::new(r).ok());
        for m in rows {
            let wanted = !handled.contains(&(rule.id, m.account.clone(), m.id.clone()))
                && recent(&m.date, now)
                && rule_matches(rule, re.as_ref(), m)
                && routing::named_projects(&extract(rule.kind, &m.subject, &m.snippet)).is_empty();
            let pair = (m.account.clone(), m.id.clone());
            if wanted && !out.contains(&pair) && out.len() < max {
                out.push(pair);
            }
        }
    }
    out
}

fn recent(date: &str, now: DateTime<Utc>) -> bool {
    DateTime::parse_from_rfc3339(date).map(|d| now - d.with_timezone(&Utc) <= Duration::hours(MAX_AGE_HOURS)).unwrap_or(false)
}

/// Plan what to send. `handled` holds `(rule, account, message)` already
/// logged; `recent_keys` holds `(rule, key)` sent within the dedupe window.
/// Rows should be newest first; a batch lists its emails oldest first.
pub fn plan(
    rules: &[Rule],
    rows: &[MailRow],
    handled: &HashSet<(i64, String, String)>,
    recent_keys: &HashSet<(i64, String)>,
    routing: &Routing,
    now: DateTime<Utc>,
) -> Plan {
    let mut out = Plan::default();
    let mut batches: BTreeMap<(i64, i64), Batch> = BTreeMap::new();
    for rule in rules.iter().filter(|r| r.enabled) {
        let re = rule.subject_regex.as_deref().and_then(|r| Regex::new(r).ok());
        if rule.subject_regex.is_some() && re.is_none() {
            continue;
        }
        let mut keys_now: HashSet<String> = HashSet::new();
        let mut seen_ids: HashSet<&str> = HashSet::new();
        for m in rows.iter().rev() {
            if !seen_ids.insert(m.id.as_str())
                || handled.contains(&(rule.id, m.account.clone(), m.id.clone()))
                || !recent(&m.date, now)
                || !rule_matches(rule, re.as_ref(), m)
            {
                continue;
            }
            let facts = extract(rule.kind, &m.subject, &m.snippet);
            let key = dedupe_key(&facts, &m.subject, &m.date, &m.id);
            let skip = |status| Skip {
                rule_id: rule.id,
                account: m.account.clone(),
                message_id: m.id.clone(),
                key: key.clone(),
                status,
                subject: m.subject.clone(),
            };
            if recent_keys.contains(&(rule.id, key.clone())) || keys_now.contains(&key) {
                out.skips.push(skip("duplicate"));
                continue;
            }
            let Some(Route { repo_id, why }) = repo_for(rule, m, &facts, routing) else {
                out.skips.push(skip("unmapped"));
                continue;
            };
            keys_now.insert(key.clone());
            batches
                .entry((rule.id, repo_id))
                .or_insert_with(|| Batch { rule: rule.clone(), repo_id, items: Vec::new() })
                .items
                .push(Item { mail: m.clone(), facts, key, why: Some(why) });
        }
    }
    out.batches = batches.into_values().collect();
    out
}

/// Gmail search for these senders over the last `days` days (the quick check
/// uses 2). Senders are validated addresses or domains, so they carry no
/// search operators.
pub fn gmail_query(senders: &[String], days: u32) -> Option<String> {
    let mut list: Vec<&str> = senders.iter().map(String::as_str).collect();
    list.sort_unstable();
    list.dedup();
    (!list.is_empty()).then(|| format!("from:({}) newer_than:{days}d", list.join(" OR ")))
}

#[cfg(test)]
#[path = "matcher_tests.rs"]
mod tests;
