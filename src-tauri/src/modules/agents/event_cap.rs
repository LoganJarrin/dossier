//! Size caps for stored stream-json lines. Tool output (`user` lines) keeps
//! its first and last few KB around a "[… N bytes truncated …]" marker, and a
//! `system/init` line keeps its scalar fields (session id, model, cwd,
//! permission mode) but not the tool, skill and plugin lists the CLI repeats
//! on every run. The driver keeps the full line in memory for its own checks;
//! only the stored and emitted copy is capped.

use std::borrow::Cow;

use serde_json::Value;

/// Longest text kept whole, in bytes.
pub const TEXT_CAP: usize = 8 * 1024;
/// Room left for the marker, so a capped text is under the cap and capping twice changes nothing.
const MARKER_ROOM: usize = 64;

fn floor_boundary(s: &str, mut i: usize) -> usize {
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn ceil_boundary(s: &str, mut i: usize) -> usize {
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

/// `s` cut to its head and tail around a marker when longer than `max` bytes.
pub fn cap_text(s: &str, max: usize) -> Option<String> {
    if s.len() <= max {
        return None;
    }
    let keep = max.saturating_sub(MARKER_ROOM) / 2;
    let head_end = floor_boundary(s, keep);
    let tail_start = ceil_boundary(s, s.len() - keep).max(head_end);
    let cut = tail_start - head_end;
    Some(format!("{}\n[… {cut} bytes truncated …]\n{}", &s[..head_end], &s[tail_start..]))
}

/// [`cap_text`] that always returns the text to keep.
pub fn capped(s: &str, max: usize) -> String {
    cap_text(s, max).unwrap_or_else(|| s.to_string())
}

/// Cap every string inside `v`; true when anything changed.
pub fn cap_strings(v: &mut Value, max: usize) -> bool {
    match v {
        Value::String(s) => match cap_text(s, max) {
            Some(c) => {
                *s = c;
                true
            }
            None => false,
        },
        Value::Array(a) => a.iter_mut().fold(false, |changed, x| cap_strings(x, max) | changed),
        Value::Object(o) => o.values_mut().fold(false, |changed, x| cap_strings(x, max) | changed),
        _ => false,
    }
}

/// A `user` line: every long string capped. `tool_use_result` (the CLI's
/// structured copy of the tool output, e.g. a whole file for an Edit) is
/// replaced by its size when it is still large, since nothing reads it.
fn cap_user(v: &mut Value) -> bool {
    let mut changed = cap_strings(v, TEXT_CAP);
    if let Some(extra) = v.get_mut("tool_use_result") {
        let bytes = extra.to_string().len();
        if bytes > TEXT_CAP {
            *extra = serde_json::json!({ "omitted": true, "bytes": bytes });
            changed = true;
        }
    }
    changed
}

/// A `system/init` line without its lists and objects.
fn trim_init(v: &mut Value) -> bool {
    let Some(o) = v.as_object_mut() else { return false };
    let before = o.len();
    o.retain(|_, x| !x.is_array() && !x.is_object());
    o.len() != before
}

/// The copy of a stream line to store and emit.
pub fn cap_line<'a>(kind: &str, subtype: Option<&str>, raw: &'a str) -> Cow<'a, str> {
    let trim: fn(&mut Value) -> bool = match (kind, subtype) {
        ("user", _) if raw.len() > TEXT_CAP => cap_user,
        ("system", Some("init")) => trim_init,
        _ => return Cow::Borrowed(raw),
    };
    let Ok(mut v) = serde_json::from_str::<Value>(raw) else { return Cow::Borrowed(raw) };
    if trim(&mut v) {
        Cow::Owned(v.to_string())
    } else {
        Cow::Borrowed(raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn short_text_is_kept_and_long_text_keeps_head_and_tail() {
        assert_eq!(cap_text("abc", 10), None);
        let long = format!("HEAD{}TAIL", "x".repeat(20_000));
        let c = cap_text(&long, TEXT_CAP).unwrap();
        assert!(c.len() <= TEXT_CAP);
        assert!(c.starts_with("HEAD") && c.ends_with("TAIL"));
        let cut = long.len() - (TEXT_CAP - MARKER_ROOM) / 2 * 2;
        assert!(c.contains(&format!("\n[… {cut} bytes truncated …]\n")));
    }

    #[test]
    fn capping_twice_changes_nothing() {
        let long = "y".repeat(50_000);
        let once = capped(&long, TEXT_CAP);
        assert_eq!(cap_text(&once, TEXT_CAP), None);
        assert_eq!(capped(&once, TEXT_CAP), once);
    }

    #[test]
    fn cuts_never_split_a_character() {
        let long = "é—🙂".repeat(5_000);
        let c = cap_text(&long, TEXT_CAP).unwrap();
        assert!(c.len() <= TEXT_CAP);
        assert!(c.starts_with('é') && c.ends_with('🙂'));
    }

    fn user_line(content: Value, extra: Value) -> String {
        json!({
            "type": "user",
            "message": {"role": "user", "content": [{"tool_use_id": "toolu_1", "type": "tool_result", "content": content, "is_error": false}]},
            "parent_tool_use_id": null,
            "session_id": "s-1",
            "uuid": "u-1",
            "timestamp": "2026-10-20T07:45:20.696Z",
            "tool_use_result": extra,
            "tool_result_meta": [{"id": "toolu_1", "permission_decision": {"decision": "accept", "source": "config", "reason_type": "mode"}}]
        })
        .to_string()
    }

    #[test]
    fn user_lines_keep_valid_json_and_cap_tool_output() {
        let body = format!("1\tfirst line\n{}\n999\tlast line", "2\tfiller\n".repeat(5_000));
        let raw = user_line(json!(body), json!({"type": "text", "file": {"filePath": "/w/a.ts", "content": body, "numLines": 999}}));
        let out = cap_line("user", None, &raw);
        assert!(matches!(out, Cow::Owned(_)));
        assert!(out.len() < 3 * TEXT_CAP, "{}", out.len());
        let v: Value = serde_json::from_str(&out).unwrap();
        let c = v["message"]["content"][0]["content"].as_str().unwrap();
        assert!(c.starts_with("1\tfirst line") && c.ends_with("999\tlast line") && c.contains("bytes truncated"));
        assert_eq!(v["message"]["content"][0]["tool_use_id"], "toolu_1");
        assert_eq!(v["tool_result_meta"][0]["id"], "toolu_1");
        assert_eq!(cap_line("user", None, &out), Cow::Borrowed(&*out), "idempotent");
    }

    #[test]
    fn array_content_and_large_structured_results_are_capped() {
        let big = "z".repeat(30_000);
        let patch: Vec<Value> = (0..2_000).map(|i| json!({"lines": [format!("+line {i}")]})).collect();
        let raw = user_line(json!([{"type": "text", "text": big}]), json!({"originalFile": "short", "structuredPatch": patch}));
        let v: Value = serde_json::from_str(&cap_line("user", None, &raw)).unwrap();
        assert!(v["message"]["content"][0]["content"][0]["text"].as_str().unwrap().len() <= TEXT_CAP);
        assert_eq!(v["tool_use_result"]["omitted"], true);
        assert!(v["tool_use_result"]["bytes"].as_u64().unwrap() > TEXT_CAP as u64);
    }

    #[test]
    fn small_and_other_lines_are_untouched() {
        let small = user_line(json!("ok"), json!({"stdout": "ok"}));
        assert!(matches!(cap_line("user", None, &small), Cow::Borrowed(_)));
        let big_assistant = json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "a".repeat(20_000)}]}}).to_string();
        assert!(matches!(cap_line("assistant", None, &big_assistant), Cow::Borrowed(_)));
        let garbage = format!("not json {}", "x".repeat(20_000));
        assert!(matches!(cap_line("user", None, &garbage), Cow::Borrowed(_)));
    }

    #[test]
    fn init_keeps_what_dossier_reads_and_drops_the_lists() {
        let raw = json!({
            "type": "system", "subtype": "init", "cwd": "/w", "session_id": "abc", "model": "claude-x",
            "permissionMode": "acceptEdits", "apiKeySource": "none", "claude_code_version": "2.0.0",
            "tools": ["Bash", "Read"], "mcp_servers": [{"name": "dossier", "status": "connected"}],
            "slash_commands": ["a"], "skills": ["s"], "plugins": [{"name": "p"}], "agents": ["x"], "capabilities": ["c"]
        })
        .to_string();
        let out = cap_line("system", Some("init"), &raw);
        let v: Value = serde_json::from_str(&out).unwrap();
        for k in ["type", "subtype", "cwd", "session_id", "model", "permissionMode", "claude_code_version"] {
            assert!(v.get(k).is_some(), "{k} kept");
        }
        for k in ["tools", "mcp_servers", "slash_commands", "skills", "plugins", "agents", "capabilities"] {
            assert!(v.get(k).is_none(), "{k} dropped");
        }
        assert!(matches!(cap_line("system", Some("init"), &out), Cow::Borrowed(_)));
        let parsed = super::super::stream::parse_line(&out).unwrap();
        assert_eq!(parsed.line, super::super::stream::Line::Init { session_id: "abc".into(), model: Some("claude-x".into()) });
    }
}
