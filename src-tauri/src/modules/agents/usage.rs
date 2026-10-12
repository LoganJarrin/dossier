//! Usage guard, pure half. Claude usage limits are shared with the owner's other
//! Claude Code sessions, so Dossier trusts what the CLI reports in its
//! stream-json output (see docs/research/claude-code-driving.md, "Usage limits"):
//! `rate_limit_event.rate_limit_info`, the assistant message's
//! `api_error_params.rate_limit_info`, and `result.api_error = usage_limit_reached`.
//! Parsing, the hold decision and resume scheduling live here as plain functions.

use serde::Serialize;
use serde_json::Value;

/// Default warning threshold, percent of the limiting window.
pub const DEFAULT_THRESHOLD_PCT: f64 = 85.0;
/// Wait this long after `resetsAt` before resuming a paused run.
pub const RESUME_GRACE_SECS: i64 = 120;
/// When the limit's reset time is unknown, try again after this long.
pub const UNKNOWN_RESET_RETRY_SECS: i64 = 30 * 60;
/// The follow-up sent on the same session when a paused run resumes.
pub const RESUME_PROMPT: &str = "Continue where you left off.";

/// What the CLI last said about the account's limit (subset Dossier acts on).
#[derive(Debug, Clone, PartialEq, Default, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LimitInfo {
    /// "allowed" | "allowed_warning" | "rejected".
    pub status: String,
    /// e.g. "five_hour", "seven_day", "seven_day_opus", "overage".
    pub limit_type: Option<String>,
    /// Fraction of the window used (usually 0–1, can exceed 1).
    pub utilization: Option<f64>,
    /// Unix epoch seconds.
    pub resets_at: Option<i64>,
    pub overage_status: Option<String>,
}

/// Parse a `rate_limit_info` object. None when it has no recognisable status.
pub fn parse_info(v: &Value) -> Option<LimitInfo> {
    let status = v["status"].as_str()?;
    if !matches!(status, "allowed" | "allowed_warning" | "rejected") {
        return None;
    }
    let limit_type = v["rateLimitType"].as_str().map(str::to_string);
    let window = limit_type.as_deref().map(|t| &v["unifiedWindows"][t]);
    let utilization = v["utilization"]
        .as_f64()
        .or_else(|| window.and_then(|w| w["utilization"].as_f64()))
        .or_else(|| max_window_utilization(v));
    let resets_at = v["resetsAt"].as_i64().or_else(|| window.and_then(|w| w["resetsAt"].as_i64()));
    Some(LimitInfo {
        status: status.into(),
        limit_type,
        utilization,
        resets_at,
        overage_status: v["overageStatus"].as_str().map(str::to_string),
    })
}

fn max_window_utilization(v: &Value) -> Option<f64> {
    v["unifiedWindows"]
        .as_object()?
        .values()
        .filter_map(|w| w["utilization"].as_f64())
        .fold(None, |acc: Option<f64>, u| Some(acc.map_or(u, |a| a.max(u))))
}

/// Limit info carried by an assistant message that wraps an API error.
pub fn info_from_assistant(raw: &Value) -> Option<LimitInfo> {
    parse_info(&raw["api_error_params"]["rate_limit_info"])
}

/// Did a turn end because the account's usage limit was reached?
/// Primary signal: `api_error == "usage_limit_reached"`. Fallback for older
/// CLIs: an error result with HTTP 429 whose text mentions a usage limit.
pub fn is_usage_limit(api_error: Option<&str>, api_error_status: Option<i64>, is_error: bool, text: &str) -> bool {
    if api_error == Some("usage_limit_reached") {
        return true;
    }
    let t = text.to_lowercase();
    let mentions = t.contains("usage limit") || t.contains("limit reached") || (t.contains("hit your") && t.contains("limit"));
    is_error && (api_error_status == Some(429) || api_error_status.is_none()) && mentions
}

/// Level shown in the status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Ok,
    Warning,
    Limited,
}

/// Utilization as a whole percent.
pub fn percent(info: &LimitInfo) -> Option<f64> {
    info.utilization.map(|u| (u * 100.0).clamp(0.0, 999.0))
}

/// The stored state no longer describes the current window once it reset.
pub fn is_stale(info: &LimitInfo, now: i64) -> bool {
    info.resets_at.map(|r| r <= now).unwrap_or(false)
}

pub fn level(info: &LimitInfo, threshold_pct: f64, now: i64) -> Level {
    if is_stale(info, now) {
        return Level::Ok;
    }
    match info.status.as_str() {
        "rejected" => Level::Limited,
        _ if percent(info).map(|p| p >= threshold_pct).unwrap_or(false) => Level::Warning,
        "allowed_warning" => Level::Warning,
        _ => Level::Ok,
    }
}

/// Should queued runs wait? Yes while the account is limited, or while the last
/// warning reports utilization at or above the threshold, until the window resets.
pub fn should_hold(info: Option<&LimitInfo>, threshold_pct: f64, now: i64) -> bool {
    let Some(info) = info else { return false };
    if is_stale(info, now) {
        return false;
    }
    match info.status.as_str() {
        "rejected" => true,
        "allowed_warning" | "allowed" => percent(info).map(|p| p >= threshold_pct).unwrap_or(false),
        _ => false,
    }
}

/// When to resume a run paused by a usage limit (unix seconds): two minutes
/// after the reset, never in the past; an unknown reset retries later.
pub fn resume_at(resets_at: Option<i64>, now: i64) -> i64 {
    match resets_at {
        Some(r) => r.max(now) + RESUME_GRACE_SECS,
        None => now + UNKNOWN_RESET_RETRY_SECS,
    }
}

/// A refusal without a reset time would hold the queue forever; assume the
/// usual retry window so the state expires on its own.
pub fn with_estimated_reset(info: LimitInfo, now: i64) -> LimitInfo {
    if info.status == "rejected" && info.resets_at.is_none() {
        LimitInfo { resets_at: Some(now + UNKNOWN_RESET_RETRY_SECS), ..info }
    } else {
        info
    }
}

pub fn resume_due(resume_at: Option<i64>, auto_resume: bool, now: i64) -> bool {
    auto_resume && resume_at.map(|r| r <= now).unwrap_or(false)
}

pub fn clamp_threshold(v: Option<f64>) -> f64 {
    v.filter(|t| t.is_finite()).unwrap_or(DEFAULT_THRESHOLD_PCT).clamp(50.0, 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_rate_limit_event_info() {
        let v = json!({"status":"allowed_warning","resetsAt":1760300000,"rateLimitType":"five_hour","utilization":0.72,"overageStatus":"rejected","isUsingOverage":false});
        let i = parse_info(&v).unwrap();
        assert_eq!(i.status, "allowed_warning");
        assert_eq!(i.limit_type.as_deref(), Some("five_hour"));
        assert_eq!(i.utilization, Some(0.72));
        assert_eq!(i.resets_at, Some(1760300000));
        assert_eq!(i.overage_status.as_deref(), Some("rejected"));
    }

    #[test]
    fn falls_back_to_unified_windows() {
        let v = json!({"status":"allowed","unifiedWindows":{"five_hour":{"utilization":0.4,"resetsAt":10},"seven_day":{"utilization":0.9,"resetsAt":20}}});
        assert_eq!(parse_info(&v).unwrap().utilization, Some(0.9));
        let typed = json!({"status":"allowed","rateLimitType":"five_hour","unifiedWindows":{"five_hour":{"utilization":0.4,"resetsAt":10},"seven_day":{"utilization":0.9,"resetsAt":20}}});
        let i = parse_info(&typed).unwrap();
        assert_eq!((i.utilization, i.resets_at), (Some(0.4), Some(10)));
    }

    #[test]
    fn rejects_unknown_status() {
        assert!(parse_info(&json!({"status":"weird"})).is_none());
        assert!(parse_info(&json!({})).is_none());
    }

    #[test]
    fn assistant_error_carries_info() {
        let raw = json!({"type":"assistant","error":"rate_limit","api_error":"usage_limit_reached","api_error_params":{"rate_limit_info":{"status":"rejected","rateLimitType":"seven_day","resetsAt":99}}});
        let i = info_from_assistant(&raw).unwrap();
        assert_eq!((i.status.as_str(), i.resets_at), ("rejected", Some(99)));
    }

    #[test]
    fn detects_usage_limit_results() {
        assert!(is_usage_limit(Some("usage_limit_reached"), Some(429), true, ""));
        assert!(is_usage_limit(None, Some(429), true, "Claude usage limit reached. Your limit will reset at 4pm"));
        assert!(!is_usage_limit(None, Some(429), true, "Overloaded"));
        assert!(!is_usage_limit(None, Some(500), true, "usage limit"));
        assert!(!is_usage_limit(None, None, false, "we discussed the usage limit"));
    }

    #[test]
    fn hold_decision() {
        let now = 1_000;
        let warn = |u: f64| LimitInfo { status: "allowed_warning".into(), utilization: Some(u), resets_at: Some(5_000), ..Default::default() };
        assert!(!should_hold(None, 85.0, now));
        assert!(should_hold(Some(&warn(0.9)), 85.0, now));
        assert!(should_hold(Some(&warn(0.85)), 85.0, now));
        assert!(!should_hold(Some(&warn(0.8)), 85.0, now));
        assert!(!should_hold(Some(&warn(0.9)), 95.0, now));
        assert!(!should_hold(Some(&warn(0.99)), 85.0, 6_000), "a reset window never holds");
        let rejected = LimitInfo { status: "rejected".into(), resets_at: Some(5_000), ..Default::default() };
        assert!(should_hold(Some(&rejected), 85.0, now));
        let no_util = LimitInfo { status: "allowed_warning".into(), ..Default::default() };
        assert!(!should_hold(Some(&no_util), 85.0, now));
    }

    #[test]
    fn levels() {
        let i = LimitInfo { status: "allowed".into(), utilization: Some(0.5), resets_at: Some(100), ..Default::default() };
        assert_eq!(level(&i, 85.0, 0), Level::Ok);
        assert_eq!(level(&LimitInfo { utilization: Some(0.9), ..i.clone() }, 85.0, 0), Level::Warning);
        assert_eq!(level(&LimitInfo { status: "allowed_warning".into(), ..i.clone() }, 85.0, 0), Level::Warning);
        assert_eq!(level(&LimitInfo { status: "rejected".into(), ..i.clone() }, 85.0, 0), Level::Limited);
        assert_eq!(level(&LimitInfo { status: "rejected".into(), ..i.clone() }, 85.0, 200), Level::Ok);
    }

    #[test]
    fn resume_scheduling() {
        assert_eq!(resume_at(Some(10_000), 1_000), 10_120);
        assert_eq!(resume_at(Some(500), 1_000), 1_120, "a past reset resumes shortly");
        assert_eq!(resume_at(None, 1_000), 1_000 + UNKNOWN_RESET_RETRY_SECS);
        assert!(resume_due(Some(100), true, 100));
        assert!(!resume_due(Some(101), true, 100));
        assert!(!resume_due(Some(100), false, 200));
        assert!(!resume_due(None, true, 200));
    }

    #[test]
    fn refusals_without_reset_expire() {
        let r = with_estimated_reset(LimitInfo { status: "rejected".into(), ..Default::default() }, 100);
        assert_eq!(r.resets_at, Some(100 + UNKNOWN_RESET_RETRY_SECS));
        let w = LimitInfo { status: "allowed".into(), ..Default::default() };
        assert_eq!(with_estimated_reset(w.clone(), 100), w);
        let known = LimitInfo { status: "rejected".into(), resets_at: Some(7), ..Default::default() };
        assert_eq!(with_estimated_reset(known.clone(), 100), known);
    }

    #[test]
    fn threshold_is_clamped() {
        assert_eq!(clamp_threshold(None), 85.0);
        assert_eq!(clamp_threshold(Some(10.0)), 50.0);
        assert_eq!(clamp_threshold(Some(120.0)), 100.0);
        assert_eq!(clamp_threshold(Some(f64::NAN)), 85.0);
    }
}
