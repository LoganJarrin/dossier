//! Pure half of the Sentry lookup: which issues a batch of emails points at,
//! and how a Sentry event (JSON from the API) becomes plain text for the
//! agent: the exception, the stack (newest call first, app code marked), a
//! few tags and the last breadcrumbs.

use std::collections::HashMap;
use std::sync::LazyLock;

use chrono::DateTime;
use regex::Regex;
use serde_json::Value;

use super::extract::Facts;
use super::matcher::Item;

/// Issues looked up per message, so a big digest stays quick and short.
pub const MAX_ISSUES: usize = 5;
/// Frames shown per stack; app frames are kept first.
const MAX_FRAMES: usize = 40;
/// Top frames always shown, even when they are system code.
const TOP_FRAMES: usize = 8;
const MAX_BREADCRUMBS: usize = 10;
/// Characters per issue and for the whole section.
pub const MAX_ISSUE_CHARS: usize = 7_000;
pub const MAX_SECTION_CHARS: usize = 24_000;
const TAGS: [&str; 6] = ["environment", "release", "os", "device", "device.family", "app.version"];

/// "https://acme.sentry.io/issues/42/" or "https://sentry.io/organizations/acme/issues/42/".
static ISSUE_LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"https?://(?:([a-z0-9][a-z0-9-]*)\.)?sentry\.io/(?:organizations/([a-z0-9][a-z0-9-]*)/)?issues/(\d+)"#)
        .expect("issue link")
});
/// Subdomains that are Sentry itself, not an organization.
const NOT_ORGS: [&str; 4] = ["www", "us", "de", "app"];

/// One issue to look up: by numeric id when a link gave one, else by short id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub org: Option<String>,
    pub issue_id: Option<String>,
    pub short_id: Option<String>,
}

impl Target {
    pub fn label(&self) -> String {
        match (&self.short_id, &self.issue_id) {
            (Some(s), _) => s.clone(),
            (None, Some(n)) => format!("issue {n}"),
            (None, None) => "issue".to_string(),
        }
    }
}

/// Every issue link in `text`, as (org, numeric id).
pub fn links_in(text: &str) -> Vec<(Option<String>, String)> {
    ISSUE_LINK
        .captures_iter(text)
        .map(|c| {
            let sub = c.get(1).map(|m| m.as_str()).filter(|s| !NOT_ORGS.contains(s));
            let org = c.get(2).map(|m| m.as_str()).or(sub).map(str::to_string);
            (org, c[3].to_string())
        })
        .collect()
}

/// The issues behind a batch: each email's short id or link, then the links
/// inside digest bodies. Deduplicated, at most `MAX_ISSUES`.
pub fn targets(items: &[Item], bodies: &HashMap<String, String>) -> Vec<Target> {
    let mut out: Vec<Target> = Vec::new();
    let push = |t: Target, out: &mut Vec<Target>| {
        let dup = out.iter().any(|o| {
            (t.short_id.is_some() && o.short_id == t.short_id) || (t.issue_id.is_some() && o.issue_id == t.issue_id)
        });
        if !dup && out.len() < MAX_ISSUES {
            out.push(t);
        }
    };
    for item in items {
        let Facts::Sentry(s) = &item.facts else { continue };
        let link = s.link.as_deref().map(links_in).and_then(|l| l.into_iter().next());
        if s.short_id.is_some() || s.issue_id.is_some() {
            let org = link.as_ref().and_then(|(o, _)| o.clone());
            push(Target { org, issue_id: s.issue_id.clone(), short_id: s.short_id.clone() }, &mut out);
            continue;
        }
        for (org, id) in bodies.get(&item.mail.id).map(|b| links_in(b)).unwrap_or_default() {
            push(Target { org, issue_id: Some(id), short_id: None }, &mut out);
        }
    }
    out
}

fn s<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|x| !x.trim().is_empty())
}

fn one_line(text: &str, max: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    format!("{}…", flat.chars().take(max).collect::<String>())
}

/// "2:05:09 PM UTC" from an RFC 3339 time or a Unix timestamp.
fn clock(v: &Value) -> String {
    let parsed = match v {
        Value::String(t) => DateTime::parse_from_rfc3339(t).ok().map(|d| d.to_utc()),
        Value::Number(n) => n.as_f64().and_then(|f| DateTime::from_timestamp(f as i64, 0)),
        _ => None,
    };
    parsed.map(|d| d.format("%-I:%M:%S %p UTC").to_string()).unwrap_or_default()
}

fn frame_line(f: &Value) -> (bool, String) {
    let app = f.get("inApp").and_then(Value::as_bool).unwrap_or(false);
    let func = s(f, "function").or_else(|| s(f, "symbol")).unwrap_or("?");
    let file = s(f, "filename").or_else(|| s(f, "absPath")).or_else(|| s(f, "module"));
    let place = match (file, f.get("lineNo").and_then(Value::as_u64)) {
        (Some(file), Some(line)) => format!(" at {file}:{line}"),
        (Some(file), None) => format!(" at {file}"),
        (None, _) => s(f, "package").map(|p| format!(" in {}", p.rsplit('/').next().unwrap_or(p))).unwrap_or_default(),
    };
    (app, format!("  {} {}{place}", if app { "★" } else { " " }, one_line(func, 160)))
}

/// Newest call first. Keeps the top frames and every app frame, up to
/// `MAX_FRAMES`, and says how many system frames were left out.
pub fn stack_lines(stacktrace: &Value) -> Vec<String> {
    let frames: Vec<&Value> = stacktrace.get("frames").and_then(Value::as_array).map(|f| f.iter().rev().collect()).unwrap_or_default();
    let (mut lines, mut hidden) = (Vec::new(), 0usize);
    for (n, f) in frames.iter().enumerate() {
        let (app, line) = frame_line(f);
        if (app || n < TOP_FRAMES) && lines.len() < MAX_FRAMES {
            lines.push(line);
        } else {
            hidden += 1;
        }
    }
    if hidden > 0 {
        lines.push(format!("  … {hidden} more frames not shown (system code)"));
    }
    lines
}

fn entry<'a>(event: &'a Value, kind: &str) -> Option<&'a Value> {
    event.get("entries")?.as_array()?.iter().find(|e| s(e, "type") == Some(kind)).and_then(|e| e.get("data"))
}

fn exception_lines(event: &Value) -> (Vec<String>, bool) {
    let Some(values) = entry(event, "exception").and_then(|d| d.get("values")).and_then(Value::as_array) else {
        return (Vec::new(), false);
    };
    let (mut lines, mut had_stack) = (Vec::new(), false);
    // Sentry lists chained exceptions oldest first; the last one was thrown.
    for ex in values.iter().rev() {
        let kind = s(ex, "type").unwrap_or("Exception");
        let value = s(ex, "value").map(|v| format!(": {}", one_line(v, 400))).unwrap_or_default();
        lines.push(format!("Exception: {kind}{value}"));
        if let Some(st) = ex.get("stacktrace").filter(|v| !v.is_null()) {
            had_stack = true;
            lines.push("Stack, newest call first (★ = this app's code):".to_string());
            lines.extend(stack_lines(st));
        }
    }
    (lines, had_stack)
}

/// The crashed thread, else the current one, else the main thread.
fn thread_lines(event: &Value) -> Vec<String> {
    let Some(threads) = entry(event, "threads").and_then(|d| d.get("values")).and_then(Value::as_array) else {
        return Vec::new();
    };
    let flag = |t: &&Value, k: &str| t.get(k).and_then(Value::as_bool).unwrap_or(false);
    let pick = threads
        .iter()
        .find(|t| flag(t, "crashed"))
        .or_else(|| threads.iter().find(|t| flag(t, "current")))
        .or_else(|| threads.iter().find(|t| t.get("id").and_then(Value::as_u64) == Some(0)));
    let Some(t) = pick.filter(|t| t.get("stacktrace").is_some_and(|v| !v.is_null())) else {
        return Vec::new();
    };
    let name = s(t, "name").map(str::to_string).unwrap_or_else(|| format!("thread {}", t.get("id").unwrap_or(&Value::Null)));
    let mut lines = vec![format!("Stack of {name}, newest call first (★ = this app's code):")];
    lines.extend(stack_lines(&t["stacktrace"]));
    lines
}

fn tag_line(event: &Value) -> Option<String> {
    let tags = event.get("tags")?.as_array()?;
    let found: Vec<String> = TAGS
        .iter()
        .filter_map(|want| {
            tags.iter().find(|t| s(t, "key") == Some(want)).and_then(|t| s(t, "value")).map(|v| format!("{want} {}", one_line(v, 80)))
        })
        .collect();
    (!found.is_empty()).then(|| found.join(" · "))
}

fn breadcrumb_lines(event: &Value) -> Vec<String> {
    let Some(crumbs) = entry(event, "breadcrumbs").and_then(|d| d.get("values")).and_then(Value::as_array) else {
        return Vec::new();
    };
    let start = crumbs.len().saturating_sub(MAX_BREADCRUMBS);
    let mut lines = vec![format!("Last {} breadcrumbs, oldest first:", crumbs.len() - start)];
    for c in &crumbs[start..] {
        let what = s(c, "message").or_else(|| s(c, "type")).unwrap_or("");
        let cat = s(c, "category").unwrap_or("event");
        let time = c.get("timestamp").map(clock).filter(|t| !t.is_empty()).map(|t| format!("{t} ")).unwrap_or_default();
        lines.push(format!("  {time}{cat}: {}", one_line(what, 200)));
    }
    lines
}

/// The text for one issue's latest event.
pub fn format_event(label: &str, event: &Value) -> String {
    let title = s(event, "title").map(|t| one_line(t, 200)).unwrap_or_default();
    let mut lines = vec![format!("── {label} · {title} ──")];
    let when = event.get("dateCreated").map(clock).unwrap_or_default();
    let id = s(event, "eventID").or_else(|| s(event, "id")).unwrap_or("?");
    lines.push(format!("Latest event {id}{}", if when.is_empty() { String::new() } else { format!(" at {when}") }));
    if let Some(tags) = tag_line(event) {
        lines.push(format!("Tags: {tags}"));
    }
    let (ex, had_stack) = exception_lines(event);
    lines.extend(ex);
    if !had_stack {
        lines.extend(thread_lines(event));
    }
    lines.extend(breadcrumb_lines(event));
    truncate(&lines.join("\n"), MAX_ISSUE_CHARS)
}

/// Cut at a line break below `max` characters and say so.
pub fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max).collect();
    let end = cut.rfind('\n').unwrap_or(cut.len());
    format!("{}\n  … (cut to keep the message short)", &cut[..end])
}

#[cfg(test)]
#[path = "sentry_trace_tests.rs"]
mod tests;
