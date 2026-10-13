//! SQLite access for mail folders: owner rules, custom folders, school
//! domains, local dismissals, and (re)filing stored messages.

use std::collections::HashSet;

use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::Value;

use super::classify::{self, Context, Rule};
use super::senders::{normalise_domain, school_candidate};
use crate::core::error::{AppError, AppResult};
use crate::modules::integrations::mail::model::MailRow;
use super::messages;
use crate::modules::integrations::accounts::store as repo;
use crate::modules::integrations::school::{self, SchoolCalendar};

/// Setting holding the owner's school domains (JSON array of strings).
pub const KEY_SCHOOL_DOMAINS: &str = "integrations.mail.schoolDomains";
/// Dismissals older than this are forgotten (the mail is long out of the window).
const DISMISS_KEEP_DAYS: i64 = 30;

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CustomFolder {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RuleDto {
    pub id: i64,
    pub pattern: String,
    pub folder: String,
}

// ---- rules ----

pub fn list_rules(c: &Connection) -> AppResult<Vec<Rule>> {
    let mut st = c.prepare("SELECT id, pattern, folder FROM integrations_mail_rules ORDER BY pattern")?;
    let rows = st
        .query_map([], |r| Ok(Rule { id: r.get(0)?, pattern: r.get(1)?, folder: r.get(2)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// A rule pattern: a lowercased full address or a domain.
pub fn normalise_pattern(raw: &str) -> AppResult<String> {
    let p = raw.trim().to_ascii_lowercase();
    if let Some((local, domain)) = p.split_once('@') {
        if !local.is_empty() && !local.contains(char::is_whitespace) && normalise_domain(domain).as_deref() == Some(domain) {
            return Ok(p);
        }
        if local.is_empty() {
            if let Some(d) = normalise_domain(domain) {
                return Ok(d);
            }
        }
    } else if let Some(d) = normalise_domain(&p) {
        return Ok(d);
    }
    Err(AppError::invalid("Enter a sender address like jane@example.com or a domain like example.com."))
}

pub fn folder_exists(c: &Connection, id: &str) -> AppResult<bool> {
    if classify::builtin(id).is_some() {
        return Ok(true);
    }
    Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM integrations_mail_folders WHERE id = ?1)", [id], |r| r.get(0))?)
}

pub fn upsert_rule(c: &Connection, pattern: &str, folder: &str) -> AppResult<RuleDto> {
    if !folder_exists(c, folder)? {
        return Err(AppError::not_found("folder"));
    }
    c.execute(
        "INSERT INTO integrations_mail_rules(pattern, folder) VALUES (?1, ?2)
         ON CONFLICT(pattern) DO UPDATE SET folder = excluded.folder",
        params![pattern, folder],
    )?;
    let id: i64 = c.query_row("SELECT id FROM integrations_mail_rules WHERE pattern = ?1", [pattern], |r| r.get(0))?;
    Ok(RuleDto { id, pattern: pattern.to_string(), folder: folder.to_string() })
}

pub fn delete_rule(c: &Connection, id: i64) -> AppResult<usize> {
    Ok(c.execute("DELETE FROM integrations_mail_rules WHERE id = ?1", [id])?)
}

// ---- custom folders ----

pub fn list_custom_folders(c: &Connection) -> AppResult<Vec<CustomFolder>> {
    let mut st = c.prepare("SELECT id, name FROM integrations_mail_folders ORDER BY created_at, name")?;
    let rows = st
        .query_map([], |r| Ok(CustomFolder { id: r.get(0)?, name: r.get(1)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// `c_` + a lowercase slug of the name, with a numeric suffix when taken.
fn folder_id(c: &Connection, name: &str) -> AppResult<String> {
    let slug: String = name
        .to_lowercase()
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let base = format!("c_{}", if slug.is_empty() { "folder".to_string() } else { slug.chars().take(40).collect() });
    for n in 0..100 {
        let id = if n == 0 { base.clone() } else { format!("{base}-{n}") };
        if !folder_exists(c, &id)? {
            return Ok(id);
        }
    }
    Err(AppError::invalid("Too many folders share that name."))
}

pub fn create_folder(c: &Connection, name: &str) -> AppResult<CustomFolder> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 40 {
        return Err(AppError::invalid("Folder names are 1 to 40 characters."));
    }
    let clash_builtin = classify::BUILTIN.iter().any(|f| f.name.eq_ignore_ascii_case(name));
    let clash_custom: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM integrations_mail_folders WHERE name = ?1 COLLATE NOCASE)",
        [name],
        |r| r.get(0),
    )?;
    if clash_builtin || clash_custom {
        return Err(AppError::invalid("A folder with that name already exists."));
    }
    let id = folder_id(c, name)?;
    c.execute("INSERT INTO integrations_mail_folders(id, name) VALUES (?1, ?2)", params![id, name])?;
    Ok(CustomFolder { id, name: name.to_string() })
}

/// Delete a custom folder and the rules pointing at it. Returns rows removed.
pub fn delete_folder(c: &mut Connection, id: &str) -> AppResult<usize> {
    let tx = c.transaction()?;
    tx.execute("DELETE FROM integrations_mail_rules WHERE folder = ?1", [id])?;
    let n = tx.execute("DELETE FROM integrations_mail_folders WHERE id = ?1", [id])?;
    tx.commit()?;
    Ok(n)
}

// ---- school domains ----

/// Domains the owner entered in Settings → Mail.
pub fn configured_school_domains(c: &Connection) -> Vec<String> {
    let v: Option<Value> = crate::core::settings::value(c, KEY_SCHOOL_DOMAINS);
    let mut out: Vec<String> = v
        .as_ref()
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).filter_map(normalise_domain).collect())
        .unwrap_or_default();
    out.dedup();
    out
}

pub fn set_school_domains(c: &Connection, domains: &[String]) -> AppResult<Vec<String>> {
    let mut clean = Vec::new();
    for d in domains {
        let n = normalise_domain(d).ok_or_else(|| AppError::invalid(format!("“{d}” is not a domain like school.org.")))?;
        if !clean.contains(&n) {
            clean.push(n);
        }
    }
    if clean.len() > 10 {
        return Err(AppError::invalid("Add at most 10 school domains."));
    }
    crate::core::settings::put(c, KEY_SCHOOL_DOMAINS, &serde_json::json!(clean))?;
    Ok(clean)
}

/// School domains inferred from what is connected: the account and calendar
/// id of the school timetable, and accounts on education-looking domains.
pub fn detected_school_domains(c: &Connection, school_calendar: Option<&SchoolCalendar>) -> AppResult<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    if let Some(s) = school_calendar {
        out.extend(school_candidate(&s.account));
        out.extend(school_candidate(&s.calendar_id));
    }
    for a in repo::list_accounts(c)? {
        if let Some(d) = school_candidate(&a.email) {
            let edu = d.ends_with(".edu") || d.contains(".edu.") || d.contains("k12") || d.contains("school");
            if edu {
                out.push(d);
            }
        }
    }
    let mut seen = HashSet::new();
    out.retain(|d| seen.insert(d.clone()));
    Ok(out)
}

pub fn school_domains(c: &Connection) -> AppResult<Vec<String>> {
    let mut all = configured_school_domains(c);
    for d in detected_school_domains(c, school::context(c).calendar.as_ref())? {
        if !all.contains(&d) {
            all.push(d);
        }
    }
    Ok(all)
}

// ---- filing ----

/// Classify rows with the current rules and school domains.
pub fn file_rows(c: &Connection, rows: Vec<MailRow>) -> AppResult<Vec<MailRow>> {
    let (rules, school) = (list_rules(c)?, school_domains(c)?);
    let ctx = Context { rules: &rules, school_domains: &school };
    Ok(rows
        .into_iter()
        .map(|mut m| {
            let p = classify::classify(&m, &ctx);
            m.folder = p.folder;
            m.folder_group = p.group;
            m
        })
        .collect())
}

/// File a fresh fetch and store it, replacing the account's previous mail.
/// Returns the filed rows (for after-sync hooks) and whether the account's
/// stored mail changed.
pub fn store_fetched_changed(c: &mut Connection, account: &str, rows: Vec<MailRow>) -> AppResult<(Vec<MailRow>, bool)> {
    let filed = file_rows(c, rows)?;
    // Nothing stored (account gone or mail off) means nothing reaches the mail automations.
    let Some(changed) = messages::replace_mail_diff(c, account, &filed)? else {
        return Ok((Vec::new(), false));
    };
    prune_dismissed(c)?;
    Ok((filed, changed))
}

/// Re-file every stored message (after a rule, folder or school change).
pub fn refile_all(c: &mut Connection) -> AppResult<usize> {
    let rows = all_mail(c)?;
    let filed = file_rows(c, rows)?;
    let placements: Vec<_> =
        filed.into_iter().map(|m| (m.account, m.id, m.folder, m.folder_group)).collect();
    messages::set_folders(c, &placements)?;
    Ok(placements.len())
}

/// Every stored message, enabled or not (refiling must not skip any).
fn all_mail(c: &Connection) -> AppResult<Vec<MailRow>> {
    let mut st = c.prepare(
        "SELECT id, account, thread_id, from_name, from_addr, subject, labels, list_id, to_me, bulk, is_newsletter
         FROM integrations_mail",
    )?;
    let rows = st
        .query_map([], |r| {
            let labels: String = r.get(6)?;
            Ok(MailRow {
                id: r.get(0)?,
                account: r.get(1)?,
                thread_id: r.get(2)?,
                from_name: r.get(3)?,
                from_addr: r.get(4)?,
                subject: r.get(5)?,
                labels: serde_json::from_str(&labels).unwrap_or_default(),
                list_id: r.get(7)?,
                to_me: r.get(8)?,
                bulk: r.get(9)?,
                is_newsletter: r.get(10)?,
                ..Default::default()
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

// ---- dismissals ----

pub fn dismiss(c: &mut Connection, account: &str, ids: &[String]) -> AppResult<()> {
    let tx = c.transaction()?;
    {
        let mut st = tx.prepare("INSERT OR IGNORE INTO integrations_mail_dismissed(account, message_id) VALUES (?1, ?2)")?;
        for id in ids {
            st.execute(params![account, id])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn restore(c: &mut Connection, account: &str, ids: &[String]) -> AppResult<()> {
    let tx = c.transaction()?;
    {
        let mut st = tx.prepare("DELETE FROM integrations_mail_dismissed WHERE account = ?1 AND message_id = ?2")?;
        for id in ids {
            st.execute(params![account, id])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn dismissed(c: &Connection) -> AppResult<HashSet<(String, String)>> {
    let mut st = c.prepare("SELECT account, message_id FROM integrations_mail_dismissed")?;
    let rows = st
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<Result<HashSet<_>, _>>()?;
    Ok(rows)
}

fn prune_dismissed(c: &Connection) -> AppResult<()> {
    c.execute(
        "DELETE FROM integrations_mail_dismissed WHERE dismissed_at < strftime('%Y-%m-%dT%H:%M:%fZ','now', ?1)",
        [format!("-{DISMISS_KEEP_DAYS} days")],
    )?;
    Ok(())
}

/// Stored, undismissed mail of enabled accounts, newest first.
pub fn visible_mail(c: &Connection) -> AppResult<Vec<MailRow>> {
    let hidden = dismissed(c)?;
    Ok(messages::list_mail(c)?
        .into_iter()
        .filter(|m| !hidden.contains(&(m.account.clone(), m.id.clone())))
        .collect())
}

/// Undismissed mail in Important + School: what the digest and Home count.
pub fn digest_mail(c: &Connection) -> AppResult<Vec<MailRow>> {
    Ok(visible_mail(c)?.into_iter().filter(|m| classify::DIGEST_FOLDERS.contains(&m.folder.as_str())).collect())
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
