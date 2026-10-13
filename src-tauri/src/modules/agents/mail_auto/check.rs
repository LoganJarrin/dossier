//! The quick check: while any rule is on, every 5 minutes search each
//! watched account for the rules' senders (`from:(a OR b) newer_than:2d`,
//! read or unread) and run the rules over what comes back. Nothing is
//! stored in Mail; the normal 30-minute sync still files everything.

use std::collections::{BTreeMap, HashSet};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use tauri::AppHandle;

use super::engine;
use regex::Regex;

use super::matcher::{gmail_query, rule_matches};
use super::model::Rule;
use super::store;
use crate::core::db::Db;
use crate::core::error::AppResult;
use crate::modules::integrations::mail::model::MailRow;
use crate::modules::integrations::mail::remote as mail_remote;
use crate::modules::integrations::accounts::store as accounts;

const EVERY: Duration = Duration::from_secs(5 * 60);
const FIRST: Duration = Duration::from_secs(120);
const MAX_RESULTS: u32 = 25;
/// Ids fetched that matched no rule (a subject filter), so they are not re-read every 5 minutes.
static IGNORED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
const IGNORED_CAP: usize = 2_000;

/// Account → senders to search for, from the enabled rules. A rule without an
/// account watches every account that has mail on.
pub fn searches(rules: &[Rule], mail_accounts: &[String]) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for rule in rules.iter().filter(|r| r.enabled) {
        let targets: Vec<String> = match &rule.account {
            Some(a) => mail_accounts.iter().filter(|m| m.eq_ignore_ascii_case(a)).cloned().collect(),
            None => mail_accounts.to_vec(),
        };
        for account in targets {
            let senders = out.entry(account).or_default();
            for s in &rule.senders {
                if !senders.contains(s) {
                    senders.push(s.clone());
                }
            }
        }
    }
    out
}

fn ignored_snapshot() -> HashSet<String> {
    IGNORED.lock().map(|g| g.clone()).unwrap_or_default()
}

fn remember_ignored(ids: impl Iterator<Item = String>) {
    if let Ok(mut g) = IGNORED.lock() {
        if g.len() > IGNORED_CAP {
            g.clear();
        }
        g.extend(ids);
    }
}

/// Ids no enabled rule matches (a subject filter); mail that matched but was
/// deferred is not in here, so it is fetched again and retried.
pub fn unmatched(rules: &[Rule], rows: &[MailRow]) -> Vec<String> {
    let compiled: Vec<(&Rule, Option<Regex>)> =
        rules.iter().filter(|r| r.enabled).map(|r| (r, r.subject_regex.as_deref().and_then(|p| Regex::new(p).ok()))).collect();
    rows.iter().filter(|m| !compiled.iter().any(|(r, re)| rule_matches(r, re.as_ref(), m))).map(|m| m.id.clone()).collect()
}

async fn check_once(app: &AppHandle, db: &Db) -> AppResult<usize> {
    let (rules, mail_accounts) = db
        .call(|c| {
            let rules = store::enabled_rules(c)?;
            let accts = accounts::list_accounts(c)?.into_iter().filter(|a| a.mail_enabled).map(|a| a.email).collect::<Vec<_>>();
            Ok((rules, accts))
        })
        .await?;
    let mut sent = 0;
    for (account, senders) in searches(&rules, &mail_accounts) {
        let Some(query) = gmail_query(&senders, 2) else { continue };
        let acct = account.clone();
        let mut skip = db.call(move |c| store::handled_ids(c, &acct)).await?;
        skip.extend(ignored_snapshot());
        let rows = match mail_remote::fetch_matching(db, &account, &query, MAX_RESULTS, &skip).await {
            Ok(rows) => rows,
            Err(e) => {
                log::info!("mail automations: quick check for {account} skipped: {e}");
                continue;
            }
        };
        remember_ignored(unmatched(&rules, &rows).into_iter());
        sent += engine::process(app, db, rows).await?;
    }
    Ok(sent)
}

pub fn start(app: AppHandle, db: Db) {
    let schedule = crate::core::jobs::Every { first: FIRST, every: EVERY, needs_network: true };
    let gate_db = db.clone();
    // No enabled rule: skip the tick before the network probe.
    let ready = move || {
        let db = gate_db.clone();
        async move { db.call(|c| store::enabled_rules(c).map(|r| !r.is_empty())).await }
    };
    crate::core::jobs::spawn_when("agents.mail_check", schedule, ready, move || {
        let (app, db) = (app.clone(), db.clone());
        async move {
            let n = check_once(&app, &db).await?;
            if n > 0 {
                log::info!("mail automations: sent {n} message(s)");
            }
            Ok(())
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(account: Option<&str>, senders: &[&str], enabled: bool) -> Rule {
        Rule {
            id: 1,
            enabled,
            name: "r".into(),
            account: account.map(str::to_string),
            senders: senders.iter().map(|s| s.to_string()).collect(),
            subject_regex: None,
            kind: crate::modules::agents::mail_auto::model::AutomationKind::Generic,
            repo_id: Some(1),
            project_repos: Default::default(),
            thread_title: "t".into(),
            model: crate::modules::agents::routing::ModelChoice::Auto,
            last_triggered: None,
            last_error: None,
        }
    }

    #[test]
    fn searches_merge_senders_per_account() {
        let accts = vec!["me@gmail.com".to_string(), "school@x.edu".to_string()];
        let rules = vec![
            rule(Some("Me@Gmail.com"), &["getsentry.com", "sentry.io"], true),
            rule(Some("me@gmail.com"), &["vercel.com", "sentry.io"], true),
            rule(None, &["ops@x.com"], true),
            rule(None, &["off.com"], false),
            rule(Some("gone@gmail.com"), &["a.com"], true),
        ];
        let s = searches(&rules, &accts);
        assert_eq!(s.len(), 2);
        assert_eq!(s["me@gmail.com"], vec!["getsentry.com", "sentry.io", "vercel.com", "ops@x.com"]);
        assert_eq!(s["school@x.edu"], vec!["ops@x.com"]);
    }

    #[test]
    fn only_mail_no_rule_wants_is_ignored() {
        let mut r = rule(None, &["vercel.com"], true);
        r.subject_regex = Some("(?i)failed".into());
        let row = |id: &str, subject: &str| MailRow { id: id.into(), from_addr: "n@vercel.com".into(), subject: subject.into(), ..Default::default() };
        let rows = vec![row("1", "Deployment failed"), row("2", "Deployment ready")];
        assert_eq!(unmatched(&[r], &rows), vec!["2"]);
    }
}
