//! "Test with latest email": compose the message a rule would send for its
//! newest matching email, without starting anything.

use std::collections::HashSet;

use chrono::Utc;
use regex::Regex;

use super::extract::{dedupe_key, extract};
use super::matcher::{gmail_query, plan, repo_for, rule_matches, Item};
use super::routing::{self, Routing};
use super::message;
use super::model::{AutomationKind, Rule, TestPreview};
use super::store;
use crate::core::db::Db;
use crate::core::error::AppResult;
use crate::modules::agents::inbox::{self, Kind};
use crate::modules::agents::store as agents_store;
use crate::modules::integrations::mail::model::MailRow;
use crate::modules::integrations::mail::{messages, remote as mail_remote};
use crate::modules::integrations::accounts::store as accounts;

/// How far back the test looks in Gmail when nothing matching is stored.
const SEARCH_DAYS: u32 = 30;

fn newest_match(rule: &Rule, rows: Vec<MailRow>) -> Option<MailRow> {
    let re = rule.subject_regex.as_deref().and_then(|r| Regex::new(r).ok());
    rows.into_iter().filter(|m| rule_matches(rule, re.as_ref(), m)).max_by(|a, b| a.date.cmp(&b.date))
}

/// The newest matching email: stored mail first, else a Gmail search.
async fn find_email(db: &Db, rule: &Rule) -> AppResult<Option<MailRow>> {
    let stored = db.call(|c| messages::list_mail(c)).await?;
    if let Some(m) = newest_match(rule, stored) {
        return Ok(Some(m));
    }
    let Some(query) = gmail_query(&rule.senders, SEARCH_DAYS) else { return Ok(None) };
    let accounts: Vec<String> = match &rule.account {
        Some(a) => vec![a.clone()],
        None => db.call(|c| accounts::list_accounts(c)).await?.into_iter().filter(|a| a.mail_enabled).map(|a| a.email).collect(),
    };
    let mut found = Vec::new();
    for email in accounts {
        match mail_remote::fetch_matching(db, &email, &query, 20, &HashSet::new()).await {
            Ok(rows) => found.extend(rows),
            Err(e) => log::warn!("mail automation test: Gmail search for {email} failed: {e}"),
        }
    }
    Ok(newest_match(rule, found))
}

fn note_for(rule: &Rule, m: &MailRow, recent: &HashSet<(i64, String)>, routing: &Routing) -> Option<String> {
    let as_enabled = Rule { enabled: true, ..rule.clone() };
    let p = plan(&[as_enabled], std::slice::from_ref(m), &HashSet::new(), recent, routing, Utc::now());
    if !rule.enabled {
        return Some("This automation is off, so nothing is sent until you turn it on.".into());
    }
    match (p.batches.is_empty(), p.skips.first().map(|s| s.status)) {
        (false, _) => None,
        (true, Some("duplicate")) => Some("This issue was already sent in the last 12 hours, so it would be skipped.".into()),
        (true, Some(_)) => Some("The project in this email belongs to no repository in Dossier, so it would be skipped. Add that repository under Agents, or map the project here.".into()),
        (true, None) => Some("This email is older than 48 hours, so the automation would not act on it.".into()),
    }
}

/// The repositories' projects, plus this email's body when its subject names none.
async fn routing_for(db: &Db, rule: &Rule, mail: &MailRow, facts: &super::extract::Facts) -> AppResult<Routing> {
    let repos = routing::repo_index(db).await?;
    let mut bodies = std::collections::HashMap::new();
    if rule.kind != AutomationKind::Generic && routing::named_projects(facts).is_empty() {
        match mail_remote::fetch_text(db, &mail.account, &mail.id).await {
            Ok(text) => {
                bodies.insert(mail.id.clone(), text);
            }
            Err(e) => log::info!("mail automation test: could not read the email body: {e}"),
        }
    }
    Ok(Routing { repos, bodies })
}

pub async fn preview(db: &Db, rule_id: i64) -> AppResult<TestPreview> {
    let (rule, recent) = db.call(move |c| Ok((store::get_rule(c, rule_id)?, store::recent_keys(c)?))).await?;
    let Some(mail) = find_email(db, &rule).await? else {
        return Ok(TestPreview {
            found: false,
            subject: None,
            date: None,
            repo_name: None,
            thread_title: rule.thread_title.clone(),
            creates_thread: false,
            header: String::new(),
            message: String::new(),
            note: Some("No email from these senders was found in the last 30 days.".into()),
        });
    };
    let facts = extract(rule.kind, &mail.subject, &mail.snippet);
    let key = dedupe_key(&facts, &mail.subject, &mail.date, &mail.id);
    let routing = routing_for(db, &rule, &mail, &facts).await?;
    let route = repo_for(&rule, &mail, &facts, &routing);
    let repo_id = route.as_ref().map(|r| r.repo_id);
    let (repo_name, creates_thread) = match repo_id {
        Some(id) => {
            db.call(move |c| Ok((agents_store::get_repo(c, id)?.name, inbox::standing(c, Kind::Mail, rule_id, id)?.is_none())))
                .await?
        }
        None => ("(no repository)".to_string(), false),
    };
    let note = note_for(&rule, &mail, &recent, &routing);
    let item = Item { mail: mail.clone(), facts, key, why: route.map(|r| r.why) };
    let items = [item];
    Ok(TestPreview {
        found: true,
        subject: Some(mail.subject.clone()),
        date: Some(mail.date.clone()),
        repo_name: repo_id.map(|_| repo_name.clone()),
        thread_title: rule.thread_title.clone(),
        creates_thread,
        header: message::header(rule.kind, &rule.name, &repo_name, &items),
        message: message::compose(rule.kind, &rule.name, &repo_name, &items),
        note,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn rule() -> Rule {
        Rule {
            id: 1,
            enabled: true,
            name: "Sentry".into(),
            account: None,
            senders: vec!["getsentry.com".into()],
            subject_regex: None,
            kind: AutomationKind::Sentry,
            repo_id: Some(1),
            project_repos: [("a".to_string(), 1)].into_iter().collect::<BTreeMap<_, _>>(),
            thread_title: "Sentry Errors".into(),
            model: crate::modules::agents::routing::ModelChoice::Auto,
            last_triggered: None,
            last_error: None,
        }
    }

    fn mail(id: &str, date: &str) -> MailRow {
        MailRow { id: id.into(), from_addr: "noreply@md.getsentry.com".into(), subject: "A-B - x".into(), date: date.into(), ..Default::default() }
    }

    #[test]
    fn picks_the_newest_matching_email() {
        let rows = vec![mail("1", "2026-10-10T00:00:00Z"), mail("2", "2026-10-12T00:00:00Z"), MailRow { from_addr: "a@b.com".into(), date: "2026-10-13T00:00:00Z".into(), ..Default::default() }];
        assert_eq!(newest_match(&rule(), rows).map(|m| m.id), Some("2".to_string()));
    }

    #[test]
    fn notes_explain_why_nothing_would_be_sent() {
        let old = mail("1", "2020-01-01T00:00:00Z");
        assert!(note_for(&rule(), &old, &HashSet::new(), &Routing::default()).unwrap().contains("older than 48 hours"));
        let off = Rule { enabled: false, ..rule() };
        assert!(note_for(&off, &old, &HashSet::new(), &Routing::default()).unwrap().contains("off"));
        let fresh = mail("2", &Utc::now().to_rfc3339());
        assert_eq!(note_for(&rule(), &fresh, &HashSet::new(), &Routing::default()), None);
        let recent: HashSet<_> = [(1, "sentry:A-B".to_string())].into_iter().collect();
        assert!(note_for(&rule(), &fresh, &recent, &Routing::default()).unwrap().contains("already sent"));
    }
}
