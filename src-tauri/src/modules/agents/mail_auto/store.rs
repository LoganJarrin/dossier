//! SQLite access for mail automations: rules (validated here), the trigger
//! log, and the seeded presets.

use std::collections::{BTreeMap, HashSet};

use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension};

use super::model::{rule_from_row, AutomationKind, Rule, RuleInput, SentMark, RULE_COLS};
use crate::core::error::{AppError, AppResult};
use crate::core::personal::MailPreset;
use crate::core::time::now_rfc3339;
use crate::modules::agents::inbox::{self, Kind};
use crate::modules::agents::routing::ModelChoice;
use crate::modules::integrations::mail::store::normalise_pattern;

/// The same issue or deployment is not sent again within this window.
pub const DEDUPE_HOURS: i64 = 12;
/// Trigger rows older than this are pruned.
const KEEP_DAYS: i64 = 30;
const SEEDED_KEY: &str = "agents.mailAutomations.seeded";

pub fn list_rules(c: &Connection) -> AppResult<Vec<Rule>> {
    let mut st = c.prepare(&format!("SELECT {RULE_COLS} FROM agents_mail_rules ORDER BY id"))?;
    let rows = st.query_map([], rule_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn get_rule(c: &Connection, id: i64) -> AppResult<Rule> {
    c.query_row(&format!("SELECT {RULE_COLS} FROM agents_mail_rules WHERE id = ?1"), [id], rule_from_row)
        .optional()?
        .ok_or_else(|| AppError::not_found("automation"))
}

pub fn enabled_rules(c: &Connection) -> AppResult<Vec<Rule>> {
    Ok(list_rules(c)?.into_iter().filter(|r| r.enabled).collect())
}

fn repo_exists(c: &Connection, id: i64) -> AppResult<bool> {
    Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM agents_repos WHERE id = ?1)", [id], |r| r.get(0))?)
}

/// Check and normalise a rule from Settings.
pub fn validate(c: &Connection, input: RuleInput) -> AppResult<RuleInput> {
    let name = input.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(AppError::invalid("Give the automation a name of 1 to 60 characters."));
    }
    let title = input.thread_title.trim().to_string();
    if title.is_empty() || title.chars().count() > 72 {
        return Err(AppError::invalid("The thread title is 1 to 72 characters."));
    }
    let mut senders = Vec::new();
    for s in input.senders.iter().filter(|s| !s.trim().is_empty()) {
        let p = normalise_pattern(s)?;
        if !senders.contains(&p) {
            senders.push(p);
        }
    }
    if senders.is_empty() || senders.len() > 10 {
        return Err(AppError::invalid("Add 1 to 10 senders, as addresses or domains."));
    }
    let subject_regex = input.subject_regex.map(|r| r.trim().to_string()).filter(|r| !r.is_empty());
    if let Some(r) = &subject_regex {
        if r.len() > 300 || Regex::new(r).is_err() {
            return Err(AppError::invalid("The subject pattern is not a valid regular expression."));
        }
    }
    let account = input.account.map(|a| a.trim().to_ascii_lowercase()).filter(|a| !a.is_empty());
    for id in input.repo_id.iter().chain(input.project_repos.values()) {
        if !repo_exists(c, *id)? {
            return Err(AppError::invalid("Pick a registered repository."));
        }
    }
    let mut projects = BTreeMap::new();
    for (k, v) in input.project_repos {
        let k = k.trim().to_ascii_lowercase();
        if k.is_empty() || k.len() > 100 || !k.chars().all(|ch| ch.is_ascii_alphanumeric() || "._-".contains(ch)) {
            return Err(AppError::invalid(format!("“{k}” is not a Vercel project name.")));
        }
        projects.insert(k, v);
    }
    if input.enabled && input.repo_id.is_none() && projects.is_empty() {
        return Err(AppError::invalid("Pick the repository the agent works in before turning this on."));
    }
    Ok(RuleInput { name, thread_title: title, senders, subject_regex, account, project_repos: projects, ..input })
}

/// Insert or update a validated rule; returns its id.
pub fn save_rule(c: &Connection, r: &RuleInput) -> AppResult<i64> {
    let senders = serde_json::to_string(&r.senders)?;
    let projects = serde_json::to_string(&r.project_repos)?;
    match r.id {
        Some(id) => {
            let n = c.execute(
                "UPDATE agents_mail_rules SET enabled = ?2, name = ?3, account = ?4, senders_json = ?5, subject_regex = ?6,
                   kind = ?7, repo_id = ?8, project_repos_json = ?9, thread_title = ?10, model = ?11, updated_at = ?12
                 WHERE id = ?1",
                params![id, r.enabled, r.name, r.account, senders, r.subject_regex, r.kind, r.repo_id, projects, r.thread_title, r.model, now_rfc3339()],
            )?;
            if n == 0 {
                return Err(AppError::not_found("automation"));
            }
            Ok(id)
        }
        None => {
            c.execute(
                "INSERT INTO agents_mail_rules(enabled, name, account, senders_json, subject_regex, kind, repo_id,
                   project_repos_json, thread_title, model) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![r.enabled, r.name, r.account, senders, r.subject_regex, r.kind, r.repo_id, projects, r.thread_title, r.model],
            )?;
            Ok(c.last_insert_rowid())
        }
    }
}

pub fn set_enabled(c: &Connection, id: i64, enabled: bool) -> AppResult<()> {
    let rule = get_rule(c, id)?;
    if enabled && rule.repo_id.is_none() && rule.project_repos.is_empty() {
        return Err(AppError::invalid("Pick the repository the agent works in before turning this on."));
    }
    c.execute("UPDATE agents_mail_rules SET enabled = ?2, updated_at = ?3 WHERE id = ?1", params![id, enabled, now_rfc3339()])?;
    Ok(())
}

pub fn delete_rule(c: &Connection, id: i64) -> AppResult<()> {
    c.execute("DELETE FROM agents_mail_rules WHERE id = ?1", [id])?;
    inbox::forget(c, Kind::Mail, id)
}

pub fn set_outcome(c: &Connection, id: i64, error: Option<&str>) -> AppResult<()> {
    match error {
        None => c.execute(
            "UPDATE agents_mail_rules SET last_triggered = ?2, last_error = NULL WHERE id = ?1",
            params![id, now_rfc3339()],
        )?,
        Some(e) => c.execute("UPDATE agents_mail_rules SET last_error = ?2 WHERE id = ?1", params![id, e])?,
    };
    Ok(())
}

// ---- trigger log ----

/// `(rule_id, account, message_id)` already handled, among `message_ids`.
pub fn handled(c: &Connection, message_ids: &[String]) -> AppResult<HashSet<(i64, String, String)>> {
    let mut st = c.prepare_cached("SELECT rule_id, account FROM agents_mail_triggers WHERE message_id = ?1")?;
    let mut out = HashSet::new();
    for id in message_ids {
        for row in st.query_map([id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
            let (rule, account) = row?;
            out.insert((rule, account, id.clone()));
        }
    }
    Ok(out)
}

/// `(rule_id, dedupe_key)` sent within the dedupe window.
pub fn recent_keys(c: &Connection) -> AppResult<HashSet<(i64, String)>> {
    let mut st = c.prepare(
        "SELECT rule_id, dedupe_key FROM agents_mail_triggers
         WHERE status = 'sent' AND created_at >= strftime('%Y-%m-%dT%H:%M:%fZ','now', ?1)",
    )?;
    let rows = st
        .query_map([format!("-{DEDUPE_HOURS} hours")], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<HashSet<_>, _>>()?;
    Ok(rows)
}

/// Message ids of `account` already handled by any rule (the quick check skips them).
pub fn handled_ids(c: &Connection, account: &str) -> AppResult<HashSet<String>> {
    let mut st = c.prepare("SELECT message_id FROM agents_mail_triggers WHERE account = ?1")?;
    let rows = st.query_map([account], |r| r.get(0))?.collect::<Result<HashSet<_>, _>>()?;
    Ok(rows)
}

/// Forget which of a disconnected account's messages were handled. Rules
/// naming the account are kept (the owner may reconnect it).
pub fn forget_account(c: &Connection, account: &str) -> AppResult<()> {
    c.execute("DELETE FROM agents_mail_triggers WHERE account = ?1", [account])?;
    Ok(())
}

pub struct LogEntry<'a> {
    pub rule_id: i64,
    pub account: &'a str,
    pub message_id: &'a str,
    pub key: &'a str,
    pub status: &'a str,
    pub thread_id: Option<&'a str>,
    pub subject: &'a str,
}

pub fn log(c: &Connection, e: &LogEntry<'_>) -> AppResult<()> {
    c.execute(
        "INSERT OR IGNORE INTO agents_mail_triggers(rule_id, account, message_id, dedupe_key, status, thread_id, subject)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![e.rule_id, e.account, e.message_id, e.key, e.status, e.thread_id, e.subject],
    )?;
    Ok(())
}

pub fn prune(c: &Connection) -> AppResult<usize> {
    Ok(c.execute(
        "DELETE FROM agents_mail_triggers WHERE created_at < strftime('%Y-%m-%dT%H:%M:%fZ','now', ?1)",
        [format!("-{KEEP_DAYS} days")],
    )?)
}

pub fn sent_marks(c: &Connection) -> AppResult<Vec<SentMark>> {
    let mut st = c.prepare(
        "SELECT t.account, t.message_id, r.name, t.thread_id, th.title, t.status
         FROM agents_mail_triggers t JOIN agents_mail_rules r ON r.id = t.rule_id
         LEFT JOIN agents_threads th ON th.id = t.thread_id
         WHERE t.status IN ('sent', 'duplicate') AND t.created_at >= strftime('%Y-%m-%dT%H:%M:%fZ','now','-7 days')
         ORDER BY t.created_at DESC LIMIT 500",
    )?;
    let rows = st
        .query_map([], |r| {
            Ok(SentMark {
                account: r.get(0)?,
                message_id: r.get(1)?,
                rule_name: r.get(2)?,
                thread_id: r.get(3)?,
                thread_title: r.get(4)?,
                status: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

// ---- presets ----

fn repo_named(c: &Connection, name: &str) -> AppResult<Option<i64>> {
    Ok(c.query_row("SELECT id FROM agents_repos WHERE name = ?1", [name], |r| r.get(0)).optional()?)
}

fn account_connected(c: &Connection, email: &str) -> bool {
    c.query_row("SELECT EXISTS(SELECT 1 FROM integrations_google_accounts WHERE email = ?1)", [email], |r| r.get(0))
        .unwrap_or(false)
}

/// Seed the presets from the personal config once. Each starts enabled when
/// `account` is connected and its repository is registered; a project whose
/// repository is not registered is left out. Presets were checked when the
/// config loaded; one that still does not fit is skipped with a warning.
pub fn seed_presets(c: &Connection, presets: &[MailPreset], account: Option<&str>) -> AppResult<usize> {
    if crate::core::settings::value(c, SEEDED_KEY).is_some() {
        return Ok(0);
    }
    let account = account.filter(|a| account_connected(c, a)).map(str::to_string);
    let mut seeded = 0;
    for p in presets {
        let (Ok(kind), Ok(model)) = (p.kind.parse::<AutomationKind>(), p.model.parse::<ModelChoice>()) else {
            log::warn!("mail automations: preset {:?} has an unknown kind or model; skipped", p.name);
            continue;
        };
        let repo_id = match &p.repo {
            Some(name) => repo_named(c, name)?,
            None => None,
        };
        let mut project_repos = BTreeMap::new();
        for (project, repo) in &p.projects {
            if let Some(id) = repo_named(c, repo)? {
                project_repos.insert(project.clone(), id);
            }
        }
        let rule = RuleInput {
            id: None,
            enabled: account.is_some() && repo_id.is_some(),
            name: p.name.clone(),
            account: account.clone(),
            senders: p.senders.clone(),
            subject_regex: p.subject_regex.clone(),
            kind,
            repo_id,
            project_repos,
            thread_title: p.thread_title.clone(),
            model,
        };
        save_rule(c, &rule)?;
        seeded += 1;
    }
    crate::core::settings::put(c, SEEDED_KEY, &serde_json::json!(true))?;
    Ok(seeded)
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
