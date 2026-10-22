//! Pure rules for help requests: which actions the owner lets Dossier
//! approve on its own, the rate limits, and when two requests are the same.

use serde_json::Value;

use super::model::{Action, NewRequest};

/// Setting: a JSON list of action names approved without a click.
pub const AUTO_APPROVE_KEY: &str = "agents.help.autoApprove";
/// What is auto-approved while the setting was never saved.
pub const DEFAULT_AUTO: &[Action] = &[Action::GithubRead];
/// Open (pending, approved or running) requests one thread may have.
pub const MAX_OPEN_PER_THREAD: i64 = 5;
/// Requests accepted across all threads in the last hour.
pub const MAX_PER_HOUR: i64 = 20;

/// Actions approved without the owner. Only auto-approvable actions count,
/// whatever the stored setting says; an unreadable setting means the default.
pub fn auto_list(setting: Option<&Value>) -> Vec<Action> {
    match setting.and_then(Value::as_array) {
        Some(list) => list
            .iter()
            .filter_map(Value::as_str)
            .filter_map(|s| s.parse::<Action>().ok())
            .filter(|a| a.auto_approvable())
            .collect(),
        None => DEFAULT_AUTO.to_vec(),
    }
}

pub fn auto_approved(setting: Option<&Value>, action: Action) -> bool {
    action.auto_approvable() && auto_list(setting).contains(&action)
}

/// Requests with the same key on one thread, while open, are merged. Actions
/// with parameters compare them; questions and manual steps compare the text.
pub fn dedupe_key(r: &NewRequest) -> String {
    match r.action {
        Action::Question | Action::Manual => format!("{}:{}", r.action.as_str(), r.reason.trim().to_lowercase()),
        _ => format!("{}:{}", r.action.as_str(), r.params),
    }
}

/// Why a new request is refused, when it is.
pub fn limit_reason(open_on_thread: i64, last_hour: i64) -> Option<String> {
    if open_on_thread >= MAX_OPEN_PER_THREAD {
        return Some(format!(
            "This thread already has {open_on_thread} help requests waiting. Finish your turn and wait for them to be answered."
        ));
    }
    if last_hour >= MAX_PER_HOUR {
        return Some("Dossier has received too many help requests in the last hour. Finish your turn with a summary of what you need.".into());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn req(action: Action, reason: &str, params: Value) -> NewRequest {
        NewRequest { action, reason: reason.into(), details: String::new(), params }
    }

    #[test]
    fn auto_approve_defaults_to_github_reads() {
        assert!(auto_approved(None, Action::GithubRead));
        assert!(!auto_approved(None, Action::PushBranch));
        assert!(!auto_approved(None, Action::LocalPreview));
        let s = json!(["push_branch", "local_preview", "open_pr", "manual", "question", "bogus"]);
        assert!(auto_approved(Some(&s), Action::PushBranch));
        assert!(auto_approved(Some(&s), Action::LocalPreview));
        assert!(!auto_approved(Some(&s), Action::GithubRead), "an explicit list replaces the default");
        assert!(!auto_approved(Some(&s), Action::OpenPr), "open_pr always needs the owner");
        assert!(!auto_approved(Some(&s), Action::Question));
        assert!(!auto_approved(Some(&s), Action::Manual));
        assert_eq!(auto_list(Some(&json!("github_read"))), vec![Action::GithubRead], "unreadable → default");
    }

    #[test]
    fn duplicates_compare_params_or_text() {
        let a = req(Action::PushBranch, "one", json!({}));
        let b = req(Action::PushBranch, "other words", json!({}));
        assert_eq!(dedupe_key(&a), dedupe_key(&b));
        let r1 = req(Action::GithubRead, "x", json!({"run_id": 1}));
        let r2 = req(Action::GithubRead, "x", json!({"run_id": 2}));
        assert_ne!(dedupe_key(&r1), dedupe_key(&r2));
        let q1 = req(Action::Question, "Which port?", json!({}));
        let q2 = req(Action::Question, " which port? ", json!({}));
        let q3 = req(Action::Question, "Which colour?", json!({}));
        assert_eq!(dedupe_key(&q1), dedupe_key(&q2));
        assert_ne!(dedupe_key(&q1), dedupe_key(&q3));
    }

    #[test]
    fn limits() {
        assert!(limit_reason(0, 0).is_none());
        assert!(limit_reason(MAX_OPEN_PER_THREAD - 1, MAX_PER_HOUR - 1).is_none());
        assert!(limit_reason(MAX_OPEN_PER_THREAD, 0).unwrap().contains("already has"));
        assert!(limit_reason(0, MAX_PER_HOUR).unwrap().contains("last hour"));
    }
}
