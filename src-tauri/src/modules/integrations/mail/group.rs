//! Collapse classified messages into list rows so bursts read as one line:
//! a GitHub PR's five notifications become "PR #12 · 5 updates", a sender in
//! a bulk folder becomes one row with a count, Important keeps every thread.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

use super::classify::{grouping_of, Grouping};
use crate::modules::integrations::google::gmail::thread_link;
use crate::modules::integrations::mail::model::MailRow;

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct InboxRow {
    pub key: String,
    pub folder: String,
    /// Sub-group inside the folder (GitHub: `owner/repo`).
    pub group: Option<String>,
    pub account: String,
    pub thread_id: String,
    /// Gmail thread for one message or thread; a Gmail search for a sender row.
    pub link: String,
    pub from_name: String,
    pub from_addr: String,
    pub subject: String,
    pub snippet: String,
    /// The newest message's time.
    pub date: String,
    pub count: usize,
    /// "PR #12" / "Issue #4" for GitHub rows.
    pub item: Option<String>,
    pub grouping: &'static str,
    /// Every message in the row, for "dismiss".
    pub message_ids: Vec<String>,
}

static ITEM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\((PR|Issue|Discussion) #(\d+)\)\s*$").expect("item regex"));
static BARE_NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(#(\d+)\)\s*$").expect("number regex"));
static PREFIXES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?i)((re|fwd?|aw)\s*:\s*)*(\[[^\]]+\]\s*)?").expect("prefix regex"));

/// "PR #12" from "[o/r] Fix login (PR #12)"; "#12" from "... (#12)".
pub fn github_item(subject: &str) -> Option<String> {
    if let Some(c) = ITEM.captures(subject) {
        return Some(format!("{} #{}", &c[1], &c[2]));
    }
    BARE_NUMBER.captures(subject).map(|c| format!("#{}", &c[1]))
}

/// The subject without "Re:" chains and a leading "[owner/repo]" tag, and
/// without the trailing item marker.
pub fn clean_github_subject(subject: &str) -> String {
    let s = PREFIXES.replace(subject, "");
    let s = ITEM.replace(&s, "");
    let s = BARE_NUMBER.replace(&s, "");
    let out = s.trim().to_string();
    if out.is_empty() { subject.trim().to_string() } else { out }
}

/// Gmail search for one sender's unread mail.
pub fn sender_link(account: &str, addr: &str) -> String {
    let q: String = format!("from:{addr} is:unread")
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'_' => (b as char).to_string(),
            b' ' => "+".to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("https://mail.google.com/mail/u/{account}/#search/{q}")
}

fn grouping_name(g: Grouping) -> &'static str {
    match g {
        Grouping::Thread => "thread",
        Grouping::GitHubItem => "github",
        Grouping::Sender => "sender",
    }
}

fn row_key(m: &MailRow, g: Grouping) -> String {
    let base = format!("{}|{}", m.folder, m.account);
    match g {
        Grouping::Sender => format!("{base}|s|{}", m.from_addr),
        Grouping::GitHubItem => match github_item(&m.subject) {
            Some(item) => format!("{base}|g|{}|{item}", m.folder_group.as_deref().unwrap_or("")),
            None => format!("{base}|t|{}", m.thread_id),
        },
        Grouping::Thread => format!("{base}|t|{}", m.thread_id),
    }
}

fn new_row(m: &MailRow, key: String, g: Grouping) -> InboxRow {
    let github = g == Grouping::GitHubItem;
    InboxRow {
        key,
        folder: m.folder.clone(),
        group: m.folder_group.clone(),
        account: m.account.clone(),
        thread_id: m.thread_id.clone(),
        link: thread_link(&m.account, &m.thread_id),
        from_name: m.from_name.clone(),
        from_addr: m.from_addr.clone(),
        subject: if github { clean_github_subject(&m.subject) } else { m.subject.clone() },
        snippet: m.snippet.clone(),
        date: m.date.clone(),
        count: 0,
        item: if github { github_item(&m.subject) } else { None },
        grouping: grouping_name(g),
        message_ids: Vec::new(),
    }
}

/// Collapse messages (newest first) into rows (newest first). The newest
/// message of each row supplies its subject, snippet and time.
pub fn collapse(messages: &[MailRow]) -> Vec<InboxRow> {
    let mut rows: Vec<InboxRow> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for m in messages {
        let g = grouping_of(&m.folder);
        let key = row_key(m, g);
        let i = *index.entry(key.clone()).or_insert_with(|| {
            rows.push(new_row(m, key, g));
            rows.len() - 1
        });
        let row = &mut rows[i];
        row.count += 1;
        row.message_ids.push(m.id.clone());
        if g == Grouping::Sender && row.count == 2 {
            row.link = sender_link(&row.account, &row.from_addr);
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(id: &str, folder: &str, thread: &str, from: &str, subject: &str, group: Option<&str>) -> MailRow {
        MailRow {
            id: id.into(),
            account: "me@x.com".into(),
            thread_id: thread.into(),
            from_name: from.split('@').next().unwrap_or_default().into(),
            from_addr: from.into(),
            subject: subject.into(),
            date: format!("2026-10-06T10:00:0{id}Z"),
            folder: folder.into(),
            folder_group: group.map(str::to_string),
            ..Default::default()
        }
    }

    #[test]
    fn github_updates_on_one_pr_become_one_row() {
        let msgs = vec![
            m("5", "github", "t1", "notifications@github.com", "Re: [acme/web] Fix login (PR #12)", Some("acme/web")),
            m("4", "github", "t1", "notifications@github.com", "Re: [acme/web] Fix login (PR #12)", Some("acme/web")),
            m("3", "github", "t9", "notifications@github.com", "[acme/web] Fix login (PR #12)", Some("acme/web")),
            m("2", "github", "t2", "notifications@github.com", "[acme/api] Crash on start (Issue #4)", Some("acme/api")),
            m("1", "github", "t3", "noreply@github.com", "[acme/web] Run failed: CI - main", Some("acme/web")),
        ];
        let rows = collapse(&msgs);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].count, 3);
        assert_eq!(rows[0].item.as_deref(), Some("PR #12"));
        assert_eq!(rows[0].subject, "Fix login");
        assert_eq!(rows[0].message_ids, vec!["5", "4", "3"]);
        assert_eq!(rows[1].item.as_deref(), Some("Issue #4"));
        assert_eq!(rows[2].item, None, "no item number: grouped by thread");
        assert_eq!(rows[2].subject, "Run failed: CI - main");
    }

    #[test]
    fn bulk_folders_collapse_by_sender() {
        let msgs = vec![
            m("3", "newsletters", "a", "news@substack.com", "Issue 3", None),
            m("2", "newsletters", "b", "news@substack.com", "Issue 2", None),
            m("1", "newsletters", "c", "digest@other.com", "Weekly", None),
        ];
        let rows = collapse(&msgs);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].count, rows[0].subject.as_str()), (2, "Issue 3"));
        assert_eq!(rows[0].link, "https://mail.google.com/mail/u/me@x.com/#search/from%3Anews%40substack.com+is%3Aunread");
        assert_eq!(rows[1].link, "https://mail.google.com/mail/u/me@x.com/#inbox/c");
    }

    #[test]
    fn important_keeps_every_thread() {
        let msgs = vec![
            m("3", "important", "a", "jane@x.com", "Re: Plan", None),
            m("2", "important", "b", "jane@x.com", "Other", None),
            m("1", "important", "a", "jane@x.com", "Plan", None),
        ];
        let rows = collapse(&msgs);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].count, 2);
        assert_eq!(rows[0].grouping, "thread");
    }

    #[test]
    fn same_sender_in_two_folders_stays_apart() {
        let msgs = vec![
            m("2", "other", "a", "x@y.com", "One", None),
            m("1", "promotions", "b", "x@y.com", "Two", None),
        ];
        assert_eq!(collapse(&msgs).len(), 2);
    }

    #[test]
    fn parses_items_and_cleans_subjects() {
        assert_eq!(github_item("[o/r] Title (PR #7)").as_deref(), Some("PR #7"));
        assert_eq!(github_item("[o/r] Title (#9)").as_deref(), Some("#9"));
        assert_eq!(github_item("[o/r] Title"), None);
        assert_eq!(clean_github_subject("RE: Re: [o/r] Title (Issue #3)"), "Title");
        assert_eq!(clean_github_subject("[o/r]"), "[o/r]");
    }
}
