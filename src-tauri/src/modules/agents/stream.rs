//! stream-json line parsing for `claude -p --output-format stream-json`.
//! Unknown event types and fields are tolerated: every line is stored raw and
//! only the fields Dossier acts on are extracted.

use serde::Deserialize;
use serde_json::Value;

use super::usage::{self, LimitInfo};

#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    Init { session_id: String, model: Option<String> },
    /// `limit` is set when the message wraps a usage-limit API error.
    Assistant { text: String, tool_uses: Vec<ToolUse>, limit: Option<LimitInfo> },
    User { tool_results: usize },
    Result(ResultInfo),
    ControlRequest(ControlRequest),
    /// `rate_limit_event`: the account's limit state changed.
    RateLimit(LimitInfo),
    Other { kind: String, subtype: Option<String> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolUse {
    pub id: String,
    pub name: String,
    pub input: Value,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ResultInfo {
    pub subtype: String,
    pub is_error: bool,
    pub num_turns: Option<i64>,
    pub result: Option<String>,
    pub total_cost_usd: Option<f64>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    /// `usage.cache_read_input_tokens`: prompt tokens served from the cache.
    pub cache_read_tokens: Option<i64>,
    /// `usage.cache_creation_input_tokens`: prompt tokens written to the cache.
    pub cache_creation_tokens: Option<i64>,
    /// Wall time of the turn as the CLI measured it (`duration_ms`).
    pub duration_ms: Option<i64>,
    pub errors: Vec<String>,
    /// Typed API error that ended the turn, e.g. "usage_limit_reached".
    pub api_error: Option<String>,
    pub api_error_status: Option<i64>,
}

impl ResultInfo {
    /// The turn ended because the account hit a Claude usage limit.
    pub fn is_usage_limit(&self) -> bool {
        let text = format!("{} {}", self.result.as_deref().unwrap_or(""), self.errors.join(" "));
        usage::is_usage_limit(self.api_error.as_deref(), self.api_error_status, self.is_error, &text)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ControlRequest {
    pub request_id: String,
    pub subtype: String,
    pub tool_name: Option<String>,
    pub input: Value,
    pub tool_use_id: Option<String>,
    /// The CLI's `permission_suggestions`: rule updates it offers for "always allow".
    pub permission_suggestions: Option<Value>,
}

#[derive(Deserialize)]
struct Raw {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    subtype: Option<String>,
    #[serde(default)]
    session_id: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    message: Option<Value>,
    #[serde(default)]
    is_error: Option<bool>,
    #[serde(default)]
    num_turns: Option<i64>,
    #[serde(default)]
    result: Option<Value>,
    #[serde(default)]
    total_cost_usd: Option<f64>,
    #[serde(default)]
    duration_ms: Option<i64>,
    #[serde(default)]
    usage: Option<Value>,
    #[serde(default)]
    errors: Option<Vec<Value>>,
    #[serde(default)]
    request_id: Option<String>,
    #[serde(default)]
    request: Option<Value>,
    #[serde(default)]
    rate_limit_info: Option<Value>,
    #[serde(default)]
    api_error: Option<String>,
    #[serde(default)]
    api_error_status: Option<i64>,
    #[serde(default)]
    api_error_params: Option<Value>,
}

/// Parsed event plus the (kind, subtype) pair used for the events table.
pub struct Parsed {
    pub line: Line,
    pub kind: String,
    pub subtype: Option<String>,
}

pub fn parse_line(raw: &str) -> Option<Parsed> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let r: Raw = match serde_json::from_str(raw) {
        Ok(r) => r,
        Err(_) => {
            return Some(Parsed {
                line: Line::Other { kind: "unparsed".into(), subtype: None },
                kind: "unparsed".into(),
                subtype: None,
            })
        }
    };
    let kind = r.kind.clone();
    let line = match r.kind.as_str() {
        "system" if r.subtype.as_deref() == Some("init") => Line::Init {
            session_id: r.session_id.clone().unwrap_or_default(),
            model: r.model.clone(),
        },
        "assistant" => parse_assistant(r.message.as_ref(), assistant_limit(&r)),
        "user" => Line::User { tool_results: count_tool_results(r.message.as_ref()) },
        "result" => Line::Result(ResultInfo {
            subtype: r.subtype.clone().unwrap_or_else(|| "success".into()),
            is_error: r.is_error.unwrap_or(false),
            num_turns: r.num_turns,
            result: r.result.as_ref().and_then(|v| v.as_str().map(str::to_string)),
            total_cost_usd: r.total_cost_usd,
            input_tokens: r.usage.as_ref().and_then(|u| u["input_tokens"].as_i64()),
            output_tokens: r.usage.as_ref().and_then(|u| u["output_tokens"].as_i64()),
            cache_read_tokens: r.usage.as_ref().and_then(|u| u["cache_read_input_tokens"].as_i64()),
            cache_creation_tokens: r.usage.as_ref().and_then(|u| u["cache_creation_input_tokens"].as_i64()),
            duration_ms: r.duration_ms,
            errors: r
                .errors
                .unwrap_or_default()
                .iter()
                .map(|e| e.as_str().map(str::to_string).unwrap_or_else(|| e.to_string()))
                .collect(),
            api_error: r.api_error.clone(),
            api_error_status: r.api_error_status,
        }),
        "rate_limit_event" => match r.rate_limit_info.as_ref().and_then(usage::parse_info) {
            Some(info) => Line::RateLimit(info),
            None => Line::Other { kind: kind.clone(), subtype: r.subtype.clone() },
        },
        "control_request" => {
            let req = r.request.unwrap_or(Value::Null);
            Line::ControlRequest(ControlRequest {
                request_id: r.request_id.unwrap_or_default(),
                subtype: req["subtype"].as_str().unwrap_or("").to_string(),
                tool_name: req["tool_name"].as_str().map(str::to_string),
                input: req.get("input").cloned().unwrap_or(Value::Null),
                tool_use_id: req["tool_use_id"].as_str().map(str::to_string),
                permission_suggestions: req.get("permission_suggestions").filter(|v| !v.is_null()).cloned(),
            })
        }
        _ => Line::Other { kind: kind.clone(), subtype: r.subtype.clone() },
    };
    let subtype = match &line {
        Line::ControlRequest(c) => Some(c.subtype.clone()),
        _ => r.subtype,
    };
    Some(Parsed { line, kind, subtype })
}

/// Limit info on an assistant message that wraps a usage-limit API error.
fn assistant_limit(r: &Raw) -> Option<LimitInfo> {
    let params = r.api_error_params.as_ref()?;
    usage::info_from_assistant(&serde_json::json!({ "api_error_params": params }))
}

fn parse_assistant(msg: Option<&Value>, limit: Option<LimitInfo>) -> Line {
    let mut text = String::new();
    let mut tool_uses = Vec::new();
    if let Some(blocks) = msg.and_then(|m| m["content"].as_array()) {
        for b in blocks {
            match b["type"].as_str() {
                Some("text") => {
                    if let Some(t) = b["text"].as_str() {
                        text.push_str(t);
                    }
                }
                Some("tool_use") => tool_uses.push(ToolUse {
                    id: b["id"].as_str().unwrap_or("").to_string(),
                    name: b["name"].as_str().unwrap_or("").to_string(),
                    input: b.get("input").cloned().unwrap_or(Value::Null),
                }),
                _ => {}
            }
        }
    } else if let Some(t) = msg.and_then(|m| m["content"].as_str()) {
        text.push_str(t);
    }
    Line::Assistant { text, tool_uses, limit }
}

fn count_tool_results(msg: Option<&Value>) -> usize {
    msg.and_then(|m| m["content"].as_array())
        .map(|a| a.iter().filter(|b| b["type"] == "tool_result").count())
        .unwrap_or(0)
}

/// stdin message for a user turn.
pub fn user_message(text: &str) -> String {
    serde_json::json!({ "type": "user", "message": { "role": "user", "content": text } }).to_string()
}

/// A user turn carrying image blocks (`attachments::image_blocks`): the
/// images first, then the text, as one stream-json user message whose
/// `content` is an Anthropic content-block array.
pub fn user_message_with_images(text: &str, images: Vec<Value>) -> String {
    let mut content = images;
    content.push(serde_json::json!({ "type": "text", "text": text }));
    serde_json::json!({ "type": "user", "message": { "role": "user", "content": content } }).to_string()
}

/// stdin message answering a `can_use_tool` request.
pub fn control_allow(request_id: &str, updated_input: Option<Value>) -> String {
    let mut inner = serde_json::json!({ "behavior": "allow" });
    if let Some(u) = updated_input {
        inner["updatedInput"] = u;
    }
    serde_json::json!({
        "type": "control_response",
        "response": { "subtype": "success", "request_id": request_id, "response": inner }
    })
    .to_string()
}

/// Allow a `can_use_tool` request and add `updated_permissions` (already
/// limited to the session by `policy::session_updates`) so the CLI stops
/// asking for matching calls until the process exits.
pub fn control_allow_session(request_id: &str, input: Value, updated_permissions: Value) -> String {
    serde_json::json!({
        "type": "control_response",
        "response": {
            "subtype": "success",
            "request_id": request_id,
            "response": { "behavior": "allow", "updatedInput": input, "updatedPermissions": updated_permissions }
        }
    })
    .to_string()
}

pub fn control_deny(request_id: &str, message: &str) -> String {
    serde_json::json!({
        "type": "control_response",
        "response": {
            "subtype": "success",
            "request_id": request_id,
            "response": { "behavior": "deny", "message": message }
        }
    })
    .to_string()
}

/// Host-initiated interrupt.
pub fn control_interrupt(request_id: &str) -> String {
    serde_json::json!({
        "type": "control_request",
        "request_id": request_id,
        "request": { "subtype": "interrupt" }
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_line() {
        let p = parse_line(r#"{"type":"system","subtype":"init","session_id":"abc","model":"claude-x","tools":[],"capabilities":["x"]}"#).unwrap();
        assert_eq!(p.line, Line::Init { session_id: "abc".into(), model: Some("claude-x".into()) });
        assert_eq!(p.kind, "system");
        assert_eq!(p.subtype.as_deref(), Some("init"));
    }

    #[test]
    fn assistant_text_and_tool_use() {
        let p = parse_line(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Hi"},{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"a"}}]},"parent_tool_use_id":null}"#).unwrap();
        match p.line {
            Line::Assistant { text, tool_uses, .. } => {
                assert_eq!(text, "Hi");
                assert_eq!(tool_uses[0].name, "Read");
            }
            _ => panic!(),
        }
    }

    #[test]
    fn user_tool_results() {
        let p = parse_line(r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"x"}]}}"#).unwrap();
        assert_eq!(p.line, Line::User { tool_results: 1 });
    }

    #[test]
    fn result_line() {
        let p = parse_line(r#"{"type":"result","subtype":"success","is_error":false,"duration_ms":125000,"duration_api_ms":90000,"num_turns":7,"result":"ok","total_cost_usd":1.5,"usage":{"input_tokens":12,"output_tokens":3400,"cache_read_input_tokens":250000,"cache_creation_input_tokens":18000}}"#).unwrap();
        match p.line {
            Line::Result(r) => {
                assert_eq!(r.result.as_deref(), Some("ok"));
                assert_eq!(r.total_cost_usd, Some(1.5));
                assert_eq!(r.duration_ms, Some(125_000));
                assert_eq!((r.input_tokens, r.output_tokens), (Some(12), Some(3400)));
                assert_eq!((r.cache_read_tokens, r.cache_creation_tokens), (Some(250_000), Some(18_000)));
            }
            other => panic!("{other:?}"),
        }
        let bare = parse_line(r#"{"type":"result","subtype":"success","result":"ok"}"#).unwrap();
        match bare.line {
            Line::Result(r) => assert_eq!((r.duration_ms, r.cache_read_tokens), (None, None)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn rate_limit_event_line() {
        let p = parse_line(r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","resetsAt":1760300000,"rateLimitType":"five_hour","utilization":0.72,"isUsingOverage":false},"uuid":"u","session_id":"s"}"#).unwrap();
        match p.line {
            Line::RateLimit(i) => {
                assert_eq!(i.status, "allowed_warning");
                assert_eq!(i.limit_type.as_deref(), Some("five_hour"));
                assert_eq!(i.resets_at, Some(1760300000));
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(p.kind, "rate_limit_event");
        let bad = parse_line(r#"{"type":"rate_limit_event","rate_limit_info":{}}"#).unwrap();
        assert!(matches!(bad.line, Line::Other { .. }));
    }

    #[test]
    fn usage_limit_result_and_assistant() {
        let a = parse_line(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"You've hit your limit"}]},"error":"rate_limit","is_api_error_message":true,"api_error_status":429,"api_error":"usage_limit_reached","api_error_params":{"rate_limit_info":{"status":"rejected","rateLimitType":"seven_day","resetsAt":42}}}"#).unwrap();
        match a.line {
            Line::Assistant { limit: Some(i), .. } => assert_eq!((i.status.as_str(), i.resets_at), ("rejected", Some(42))),
            other => panic!("{other:?}"),
        }
        let r = parse_line(r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"api_error":"usage_limit_reached","num_turns":3,"result":"You've hit your limit","total_cost_usd":0.1,"usage":{}}"#).unwrap();
        match r.line {
            Line::Result(info) => assert!(info.is_usage_limit()),
            other => panic!("{other:?}"),
        }
        let ok = parse_line(r#"{"type":"result","subtype":"success","is_error":false,"result":"done"}"#).unwrap();
        match ok.line {
            Line::Result(info) => assert!(!info.is_usage_limit()),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn control_request_line() {
        let p = parse_line(r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"ls"},"tool_use_id":"tu"}}"#).unwrap();
        match p.line {
            Line::ControlRequest(c) => {
                assert_eq!(c.request_id, "r1");
                assert_eq!(c.tool_name.as_deref(), Some("Bash"));
                assert_eq!(c.input["command"], "ls");
                assert_eq!(c.permission_suggestions, None);
            }
            _ => panic!(),
        }
        assert_eq!(p.subtype.as_deref(), Some("can_use_tool"));
    }

    #[test]
    fn unknown_and_garbage_lines_survive() {
        let p = parse_line(r#"{"type":"stream_event","event":{}}"#).unwrap();
        assert_eq!(p.line, Line::Other { kind: "stream_event".into(), subtype: None });
        let g = parse_line("not json").unwrap();
        assert_eq!(g.kind, "unparsed");
        assert!(parse_line("   ").is_none());
    }

    #[test]
    fn stdin_messages_shape() {
        let v: Value = serde_json::from_str(&user_message("hi")).unwrap();
        assert_eq!(v["message"]["content"], "hi");
        let img = serde_json::json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "AAAA" } });
        let m: Value = serde_json::from_str(&user_message_with_images("look", vec![img])).unwrap();
        assert_eq!(m["type"], "user");
        assert_eq!(m["message"]["content"][0]["source"]["media_type"], "image/png");
        assert_eq!(m["message"]["content"][1], serde_json::json!({ "type": "text", "text": "look" }));
        let a: Value = serde_json::from_str(&control_allow("r", Some(serde_json::json!({"x":1})))).unwrap();
        assert_eq!(a["response"]["response"]["updatedInput"]["x"], 1);
        let d: Value = serde_json::from_str(&control_deny("r", "no")).unwrap();
        assert_eq!(d["response"]["response"]["behavior"], "deny");
    }

    #[test]
    fn session_allow_round_trips_the_suggestions() {
        let raw = r#"{"type":"control_request","request_id":"r2","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"npm test"},
            "permission_suggestions":[{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"npm test:*"}],"behavior":"allow","destination":"localSettings"},
                                      {"type":"setMode","mode":"acceptEdits","destination":"session"}]}}"#;
        let Line::ControlRequest(c) = parse_line(raw).unwrap().line else { panic!() };
        let stored = super::super::policy::session_updates("Bash", c.permission_suggestions.as_ref()).unwrap().to_string();
        let back: Value = serde_json::from_str(&stored).unwrap();
        let v: Value = serde_json::from_str(&control_allow_session("r2", c.input.clone(), back)).unwrap();
        let resp = &v["response"]["response"];
        assert_eq!(v["response"]["request_id"], "r2");
        assert_eq!(resp["behavior"], "allow");
        assert_eq!(resp["updatedInput"]["command"], "npm test");
        assert_eq!(
            resp["updatedPermissions"],
            serde_json::json!([{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"npm test:*"}],"behavior":"allow","destination":"session"}])
        );
    }
}
