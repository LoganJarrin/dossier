//! Daily mail digest. Only sender names, subjects and snippets of accounts
//! with "AI summaries" on are sent to the model, with email addresses and
//! phone numbers removed. Other accounts get a deterministic digest.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::google::gmail::thread_link;
use super::mail::model::MailRow;
use crate::core::text::truncate_chars;
use crate::core::time::now_utc;
use crate::core::error::{AppError, AppResult};
use crate::core::llm::{self, LlmOptions};

static EMAIL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}").expect("email regex"));
static PHONE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\+?\(?\d[\d\s().-]{7,}\d").expect("phone regex"));

pub const GROUPS: [(&str, &str); 3] = [("action", "Needs action"), ("fyi", "FYI"), ("newsletter", "Newsletters")];

/// Remove email addresses and phone-number-like runs of 9+ digits (dates
/// such as 2026-10-06 have 8 and survive).
pub fn sanitize(s: &str) -> String {
    let s = EMAIL.replace_all(s, "[email]");
    PHONE
        .replace_all(&s, |c: &regex::Captures| {
            let digits = c[0].chars().filter(char::is_ascii_digit).count();
            if digits >= 9 { "[phone]".to_string() } else { c[0].to_string() }
        })
        .into_owned()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DigestLine {
    pub text: String,
    pub account: String,
    pub thread_id: String,
    /// The Gmail message the line is about, so the in-app reader can open it.
    /// Digests stored before this field have none; the reader then resolves
    /// the thread through `integrations_mail_resolve`.
    #[serde(default)]
    pub message_id: Option<String>,
    pub link: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DigestSection {
    pub key: String,
    pub title: String,
    pub items: Vec<DigestLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MailDigest {
    pub generated_at: String,
    pub message_count: usize,
    pub sections: Vec<DigestSection>,
    #[serde(default)]
    pub ai_error: Option<String>,
}

/// What the model must return.
#[derive(Debug, Deserialize)]
struct ModelOut {
    items: Vec<ModelItem>,
}

#[derive(Debug, Deserialize)]
struct ModelItem {
    #[serde(rename = "ref")]
    reference: usize,
    group: String,
    line: String,
}

pub const SYSTEM: &str = "You triage a person's unread email into a short morning digest. \
You receive numbered messages with sender name, subject and a snippet. For every message return \
one entry with its number as \"ref\", a \"group\" of \"action\" (the reader must reply, decide, \
pay, sign or attend something), \"fyi\" (useful to know, nothing to do) or \"newsletter\" (bulk \
or subscription mail), and a \"line\": one plain sentence under 20 words that says what the \
message is about and, for action items, what is being asked and any deadline. Do not invent \
facts, do not include email addresses or phone numbers, and do not use emojis. \
Output: {\"items\":[{\"ref\":1,\"group\":\"action\",\"line\":\"...\"}]}";

pub fn build_prompt(msgs: &[&MailRow]) -> String {
    let mut out = String::from("Messages:\n");
    for (i, m) in msgs.iter().enumerate() {
        out.push_str(&format!(
            "[{}] From: {} | Subject: {} | Snippet: {}{}\n",
            i + 1,
            sanitize(&m.from_name),
            sanitize(&m.subject),
            sanitize(&truncate_chars(&m.snippet, 300)),
            if m.is_newsletter { " | (has unsubscribe header)" } else { "" }
        ));
    }
    out
}

fn line_for(m: &MailRow, text: String) -> DigestLine {
    DigestLine {
        text,
        account: m.account.clone(),
        thread_id: m.thread_id.clone(),
        message_id: Some(m.id.clone()),
        link: thread_link(&m.account, &m.thread_id),
    }
}

/// Validate the model's JSON and map refs back to messages.
pub fn apply_model_output(json: &str, msgs: &[&MailRow]) -> AppResult<Vec<(String, DigestLine)>> {
    let out: ModelOut = serde_json::from_str(json)
        .map_err(|e| AppError::External(format!("the digest JSON was malformed: {e}")))?;
    let mut seen = vec![false; msgs.len()];
    let mut lines = Vec::new();
    for it in out.items {
        let idx = it.reference.checked_sub(1).filter(|i| *i < msgs.len());
        let Some(idx) = idx else { continue };
        if seen[idx] || !GROUPS.iter().any(|(k, _)| *k == it.group) {
            continue;
        }
        let text = truncate_chars(&sanitize(it.line.trim()), 200);
        if text.is_empty() {
            continue;
        }
        seen[idx] = true;
        lines.push((it.group, line_for(msgs[idx], text)));
    }
    // Anything the model skipped still shows up, deterministically.
    for (m, _) in msgs.iter().zip(&seen).filter(|(_, s)| !**s) {
        lines.push(fallback_line(m));
    }
    Ok(lines)
}

/// Deterministic grouping: newsletters by List-Unsubscribe, everything else FYI.
pub fn fallback_line(m: &MailRow) -> (String, DigestLine) {
    let group = if m.is_newsletter { "newsletter" } else { "fyi" };
    (group.to_string(), line_for(m, format!("{} — {}", m.from_name, m.subject)))
}

pub fn assemble(lines: Vec<(String, DigestLine)>, count: usize, ai_error: Option<String>) -> MailDigest {
    let sections = GROUPS
        .iter()
        .map(|(key, title)| DigestSection {
            key: key.to_string(),
            title: title.to_string(),
            items: lines.iter().filter(|(g, _)| g == key).map(|(_, l)| l.clone()).collect(),
        })
        .collect();
    MailDigest { generated_at: now_utc(), message_count: count, sections, ai_error }
}

/// Build a digest from stored mail. `ai_accounts` lists accounts allowing AI.
pub async fn build(mail: &[MailRow], ai_accounts: &[String]) -> MailDigest {
    let (ai, plain): (Vec<&MailRow>, Vec<&MailRow>) = mail.iter().partition(|m| ai_accounts.contains(&m.account));
    let mut lines: Vec<(String, DigestLine)> = plain.iter().map(|m| fallback_line(m)).collect();
    let mut ai_error = None;
    if !ai.is_empty() {
        let ai: Vec<&MailRow> = ai.into_iter().take(60).collect();
        let opts = LlmOptions { max_tokens: 4000, json: true, ..Default::default() };
        let res = match llm::complete(SYSTEM, &build_prompt(&ai), &opts).await {
            Ok(json) => apply_model_output(&json, &ai),
            Err(e) => Err(e),
        };
        match res {
            Ok(l) => lines.extend(l),
            Err(e) => {
                ai_error = Some(e.to_string());
                lines.extend(ai.iter().map(|m| fallback_line(m)));
            }
        }
    }
    assemble(lines, mail.len(), ai_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mail(id: &str, newsletter: bool) -> MailRow {
        MailRow {
            id: id.into(),
            account: "me@x.com".into(),
            thread_id: format!("t{id}"),
            from_name: "Jane".into(),
            from_addr: "jane@x.com".into(),
            subject: format!("Subject {id}"),
            snippet: "Call me at +1 (415) 555-0100 or mail jane.doe@example.org".into(),
            date: "2026-10-06T10:00:00Z".into(),
            is_newsletter: newsletter,
            ..Default::default()
        }
    }

    #[test]
    fn sanitize_strips_addresses_and_phones() {
        let s = sanitize("Call +1 (415) 555-0100, or 020 7946 0958, mail a.b+c@ex.co.uk on 2026-10-06");
        assert!(!s.contains("415") && !s.contains("7946") && !s.contains("a.b+c"));
        assert!(s.contains("[phone]") && s.contains("[email]"));
        assert!(s.contains("2026-10-06"), "short dates survive: {s}");
    }

    #[test]
    fn prompt_never_contains_addresses() {
        let m = mail("1", false);
        let p = build_prompt(&[&m]);
        assert!(!p.contains("jane.doe@example.org"));
        assert!(!p.contains("jane@x.com"));
        assert!(p.contains("[1] From: Jane | Subject: Subject 1"));
    }

    #[test]
    fn validates_model_output() {
        let (a, b, c) = (mail("1", false), mail("2", true), mail("3", false));
        let msgs = vec![&a, &b, &c];
        let json = r#"{"items":[{"ref":1,"group":"action","line":"Jane asks for a review by Friday."},
            {"ref":1,"group":"fyi","line":"dup"},{"ref":9,"group":"fyi","line":"out of range"},
            {"ref":2,"group":"spam","line":"bad group"}]}"#;
        let lines = apply_model_output(json, &msgs).unwrap();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].0, "action");
        assert_eq!(lines[0].1.link, "https://mail.google.com/mail/u/me@x.com/#inbox/t1");
        assert_eq!(lines[0].1.message_id.as_deref(), Some("1"));
        // ref 2 had an invalid group and ref 3 was skipped: both fall back.
        assert_eq!(lines[1].0, "newsletter");
        assert_eq!(lines[2].0, "fyi");
        assert!(apply_model_output("{\"nope\":1}", &msgs).is_err());
    }

    #[test]
    fn assembles_three_sections() {
        let m = mail("1", true);
        let d = assemble(vec![fallback_line(&m)], 1, None);
        assert_eq!(d.sections.len(), 3);
        assert_eq!(d.sections[2].items.len(), 1);
        assert_eq!(d.sections[0].title, "Needs action");
    }

    #[test]
    fn reads_digests_stored_without_message_ids() {
        let old = r#"{"text":"Jane asks","account":"me@x.com","threadId":"t1","link":"https://mail.google.com/mail/u/me@x.com/#inbox/t1"}"#;
        let line: DigestLine = serde_json::from_str(old).unwrap();
        assert_eq!(line.message_id, None);
        assert_eq!(line.thread_id, "t1");
        let json = serde_json::to_string(&line_for(&mail("7", false), "x".into())).unwrap();
        assert!(json.contains("\"messageId\":\"7\""), "{json}");
    }
}
