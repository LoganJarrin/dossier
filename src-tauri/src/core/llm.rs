//! Shared LLM completion helper. Uses the Anthropic Messages API when the
//! keychain holds `core.anthropic`; otherwise falls back to the user's Claude
//! subscription through the `claude` CLI in headless print mode.

use std::process::Stdio;
use std::sync::LazyLock;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;

use super::error::{AppError, AppResult};
use super::secrets;

pub const ANTHROPIC_SECRET: &str = "core.anthropic";
pub const DEFAULT_MODEL: &str = "claude-opus-5-5";
const MESSAGES_URL: &str = "https://api.anthropic.com/v1/messages";
const ANTHROPIC_VERSION: &str = "2023-06-01";
const API_TIMEOUT: Duration = Duration::from_secs(60);
const CLI_TIMEOUT: Duration = Duration::from_secs(240);
/// One pooled client; each request sets its own total timeout.
static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
});
/// Folder (under the temp dir) Dossier's own headless CLI calls run in, and
/// the env marker they carry, so hook ingestion can tell them apart from the
/// owner's sessions.
pub const INTERNAL_DIR: &str = "dossier-llm";
pub const INTERNAL_ENV: &str = "DOSSIER_INTERNAL";

/// A session cwd that belongs to Dossier's own calls: the internal folder, or
/// `/` (where a GUI app's children start and where older calls ran).
pub fn is_internal_cwd(cwd: &str) -> bool {
    let c = cwd.trim().trim_end_matches('/');
    c.is_empty() || c == INTERNAL_DIR || c.ends_with(&format!("/{INTERNAL_DIR}"))
}

fn internal_dir() -> Option<std::path::PathBuf> {
    let dir = std::env::temp_dir().join(INTERNAL_DIR);
    match std::fs::create_dir_all(&dir) {
        Ok(()) => Some(dir),
        Err(e) => {
            log::warn!("llm: could not create {}: {e}", dir.display());
            None
        }
    }
}
const JSON_INSTRUCTION: &str =
    "Respond with a single JSON object only. Do not add prose, explanations or code fences.";

/// Tools the CLI fallback may use when [`LlmOptions::web`] is set: read-only
/// web access, nothing that touches the machine.
pub const WEB_TOOLS: &str = "WebSearch,WebFetch";
const WEB_MAX_TURNS: &str = "12";

#[derive(Debug, Clone)]
pub struct LlmOptions {
    pub model: Option<String>,
    pub max_tokens: u32,
    pub json: bool,
    /// Let the `claude` CLI fallback search and read the web. The API path
    /// stays tool-less; use [`has_api_key`] to know which path will run.
    pub web: bool,
    /// Overrides the default API / CLI timeout.
    pub timeout: Option<Duration>,
}

impl Default for LlmOptions {
    fn default() -> Self {
        Self { model: None, max_tokens: 4096, json: false, web: false, timeout: None }
    }
}

/// Whether completions go to the Anthropic API (a key is saved) rather than
/// the `claude` CLI.
pub async fn has_api_key() -> AppResult<bool> {
    let key = tokio::task::spawn_blocking(|| secrets::get(ANTHROPIC_SECRET)).await??;
    Ok(key.is_some_and(|k| !k.trim().is_empty()))
}

/// Complete `user` under `system`. Returns the model's text (for `json`, the
/// extracted JSON object text).
pub async fn complete(system: &str, user: &str, opts: &LlmOptions) -> AppResult<String> {
    let key = tokio::task::spawn_blocking(|| secrets::get(ANTHROPIC_SECRET)).await??;
    let text = match key {
        Some(key) if !key.trim().is_empty() => complete_api(&key, system, user, opts).await?,
        _ => complete_cli(system, user, opts).await?,
    };
    if opts.json {
        Ok(extract_json(&text)
            .ok_or_else(|| AppError::External("the model did not return JSON".into()))?
            .to_string())
    } else {
        Ok(text)
    }
}

/// Every prompt asks for US clock times, so no caller has to.
const CLOCK_RULE: &str = "Write any clock time in US 12-hour form with AM/PM (4:30 PM), never 24-hour time.";

fn effective_system(system: &str, json: bool) -> String {
    if json {
        format!("{CLOCK_RULE} {system}\n\n{JSON_INSTRUCTION}")
    } else {
        format!("{CLOCK_RULE} {system}")
    }
}

/// Body for `POST /v1/messages`, with the static system block cached.
pub fn build_request_body(system: &str, user: &str, opts: &LlmOptions) -> Value {
    json!({
        "model": opts.model.as_deref().unwrap_or(DEFAULT_MODEL),
        "max_tokens": opts.max_tokens,
        "system": [{
            "type": "text",
            "text": effective_system(system, opts.json),
            "cache_control": { "type": "ephemeral" }
        }],
        "messages": [{ "role": "user", "content": user }]
    })
}

/// Join the text blocks of a Messages API response, or surface its error.
pub fn parse_messages_response(v: &Value) -> AppResult<String> {
    if let Some(err) = v.get("error") {
        let msg = err.get("message").and_then(Value::as_str).unwrap_or("unknown error");
        return Err(AppError::External(format!("Anthropic API: {msg}")));
    }
    let blocks = v
        .get("content")
        .and_then(Value::as_array)
        .ok_or_else(|| AppError::External("Anthropic API: response had no content".into()))?;
    let text: String = blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|b| b.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("");
    if text.trim().is_empty() {
        return Err(AppError::External("Anthropic API returned an empty answer".into()));
    }
    Ok(text)
}

async fn complete_api(key: &str, system: &str, user: &str, opts: &LlmOptions) -> AppResult<String> {
    let res = CLIENT
        .post(MESSAGES_URL)
        .timeout(opts.timeout.unwrap_or(API_TIMEOUT))
        .header("x-api-key", key)
        .header("anthropic-version", ANTHROPIC_VERSION)
        .json(&build_request_body(system, user, opts))
        .send()
        .await
        .map_err(|e| AppError::External(format!("Anthropic API unreachable: {e}")))?;
    let status = res.status();
    let body: Value = res
        .json()
        .await
        .map_err(|e| AppError::External(format!("Anthropic API sent an unreadable reply ({status}): {e}")))?;
    if !status.is_success() && body.get("error").is_none() {
        return Err(AppError::External(format!("Anthropic API failed with HTTP {status}")));
    }
    parse_messages_response(&body)
}

/// Arguments for the headless CLI fallback (prompt goes over stdin); `web` allows only [`WEB_TOOLS`], pre-approved, with
/// enough turns to search and read before answering.
pub fn build_cli_args(system: &str, json: bool, web: bool) -> Vec<String> {
    let (tools, turns) = if web { (WEB_TOOLS, WEB_MAX_TURNS) } else { ("", "1") };
    let mut args: Vec<String> = ["-p", "--output-format", "json", "--model", "opus", "--tools", tools, "--max-turns", turns]
        .iter()
        .map(|s| s.to_string())
        .collect();
    if web {
        args.extend(["--allowedTools".to_string(), WEB_TOOLS.to_string()]);
    }
    args.extend(["--no-session-persistence".to_string(), "--append-system-prompt".to_string()]);
    args.push(effective_system(system, json));
    args
}

/// Read the `result` field of `claude -p --output-format json` output.
pub fn parse_cli_output(stdout: &str) -> AppResult<String> {
    let v: Value = serde_json::from_str(stdout.trim()).map_err(|_| {
        AppError::External("the Claude CLI returned output that is not JSON".into())
    })?;
    let is_error = v.get("is_error").and_then(Value::as_bool).unwrap_or(false);
    let result = v.get("result").and_then(Value::as_str).unwrap_or_default();
    if is_error || result.trim().is_empty() {
        let detail = if result.is_empty() {
            v.get("subtype").and_then(Value::as_str).unwrap_or("no result").to_string()
        } else {
            result.chars().take(300).collect()
        };
        return Err(AppError::External(format!("the Claude CLI failed: {detail}")));
    }
    Ok(result.to_string())
}

async fn complete_cli(system: &str, user: &str, opts: &LlmOptions) -> AppResult<String> {
    let args = build_cli_args(system, opts.json, opts.web);
    let bin = super::proc::find("claude").ok_or_else(cli_missing)?;
    let mut cmd = tokio::process::Command::new(&bin);
    if let Some(dir) = internal_dir() {
        cmd.current_dir(dir);
    }
    let spawned = cmd
        .env(INTERNAL_ENV, "1")
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(cli_missing()),
        Err(e) => return Err(AppError::External(format!("could not start the Claude CLI: {e}"))),
    };
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(user.as_bytes()).await?;
        stdin.shutdown().await?;
    }
    let out = tokio::time::timeout(opts.timeout.unwrap_or(CLI_TIMEOUT), child.wait_with_output())
        .await
        .map_err(|_| AppError::External("the Claude CLI timed out".into()))??;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() && stdout.trim().is_empty() {
        let err = String::from_utf8_lossy(&out.stderr);
        let err: String = err.chars().take(300).collect();
        return Err(AppError::External(format!("the Claude CLI failed: {}", err.trim())));
    }
    parse_cli_output(&stdout)
}

fn cli_missing() -> AppError {
    AppError::External(
        "No Anthropic API key is saved and the `claude` CLI was not found. Add a key in Settings \
         or install Claude Code and sign in with your subscription."
            .into(),
    )
}

/// Pull the outermost JSON object out of model text (tolerates code fences).
pub fn extract_json(text: &str) -> Option<&str> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    (end > start).then(|| &text[start..=end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internal_cwds_are_recognised() {
        assert!(is_internal_cwd("/"));
        assert!(is_internal_cwd("/private/var/folders/x/T/dossier-llm/"));
        assert!(!is_internal_cwd("/Users/x/FitnessApp"));
        assert!(!is_internal_cwd("/Users/x/not-dossier-llm-x"));
    }


    #[test]
    fn request_body_caches_system_and_defaults_model() {
        let opts = LlmOptions { json: true, ..Default::default() };
        let b = build_request_body("sys", "hello", &opts);
        assert_eq!(b["model"], DEFAULT_MODEL);
        assert_eq!(b["max_tokens"], 4096);
        assert_eq!(b["system"][0]["cache_control"]["type"], "ephemeral");
        assert!(b["system"][0]["text"].as_str().unwrap().contains("JSON object only"));
        assert_eq!(b["messages"][0]["role"], "user");
        assert_eq!(b["messages"][0]["content"], "hello");
    }

    #[test]
    fn request_body_respects_model_override() {
        let opts = LlmOptions { model: Some("claude-x".into()), max_tokens: 10, ..Default::default() };
        let b = build_request_body("sys", "u", &opts);
        assert_eq!(b["model"], "claude-x");
        assert_eq!(b["system"][0]["text"], format!("{CLOCK_RULE} sys"));
    }

    #[test]
    fn parses_text_blocks_and_errors() {
        let ok = json!({"content":[{"type":"text","text":"a"},{"type":"tool_use"},{"type":"text","text":"b"}]});
        assert_eq!(parse_messages_response(&ok).unwrap(), "ab");
        let err = json!({"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}});
        assert!(parse_messages_response(&err).unwrap_err().to_string().contains("Overloaded"));
        assert!(parse_messages_response(&json!({"content":[]})).is_err());
    }

    #[test]
    fn cli_args_put_system_last() {
        let a = build_cli_args("be neutral", false, false);
        assert_eq!(a[0], "-p");
        let i = a.iter().position(|x| x == "--tools").unwrap();
        assert_eq!(a[i + 1], "");
        assert_eq!(a.last().unwrap(), &format!("{CLOCK_RULE} be neutral"));
        assert!(a.contains(&"--no-session-persistence".to_string()));
        assert!(!a.contains(&"--allowedTools".to_string()));
    }

    #[test]
    fn web_cli_args_allow_only_web_tools() {
        let a = build_cli_args("research", true, true);
        let i = a.iter().position(|x| x == "--tools").unwrap();
        assert_eq!(a[i + 1], WEB_TOOLS);
        let j = a.iter().position(|x| x == "--allowedTools").unwrap();
        assert_eq!(a[j + 1], WEB_TOOLS);
        let t = a.iter().position(|x| x == "--max-turns").unwrap();
        assert_eq!(a[t + 1], WEB_MAX_TURNS);
        assert!(a.last().unwrap().starts_with(&format!("{CLOCK_RULE} research")));
    }

    #[test]
    fn parses_cli_output() {
        let ok = r#"{"type":"result","subtype":"success","is_error":false,"result":"hi"}"#;
        assert_eq!(parse_cli_output(ok).unwrap(), "hi");
        let bad = r#"{"type":"result","subtype":"error_max_turns","is_error":true}"#;
        assert!(parse_cli_output(bad).is_err());
        assert!(parse_cli_output("not json").is_err());
    }

    #[test]
    fn extracts_json_from_fenced_text() {
        assert_eq!(extract_json("```json\n{\"a\":{\"b\":1}}\n```"), Some("{\"a\":{\"b\":1}}"));
        assert_eq!(extract_json("nothing"), None);
    }
}
