//! What changed between two snapshots of an app, as notification text. Pure.
//! The first snapshot of an app (nothing stored yet) never notifies, so
//! saving the key does not raise a burst of notifications.

use super::model::AppSnapshot;
use super::states;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

/// Notices for the move from `prev` to `next`: a version state change, and a
/// newest build that finished (or failed) processing.
pub fn notices(prev: Option<&AppSnapshot>, next: &AppSnapshot) -> Vec<Notice> {
    let Some(prev) = prev else { return Vec::new() };
    let mut out = Vec::new();
    out.extend(version_notice(prev, next));
    out.extend(build_notice(prev, next));
    out
}

fn version_notice(prev: &AppSnapshot, next: &AppSnapshot) -> Option<Notice> {
    let v = next.version.as_ref()?;
    let before = prev.version.as_ref().filter(|p| p.id == v.id).map(|p| p.state.as_str());
    if before == Some(v.state.as_str()) || v.state.is_empty() {
        return None;
    }
    // A brand-new version only matters once it leaves Prepare for Submission.
    if before.is_none() && v.state == "PREPARE_FOR_SUBMISSION" {
        return None;
    }
    let label = states::version_label(&v.state);
    let title = format!("App Store · {} {} is {label}", next.app.name, v.version_string);
    let body = if states::is_approved(&v.state) && !before.is_some_and(states::is_approved) {
        match states::next_minor(&v.version_string) {
            Some(n) => format!("Apple approved it. Next build should bump MARKETING_VERSION to {n}."),
            None => "Apple approved it.".to_string(),
        }
    } else if states::is_rejected(&v.state) {
        "Apple's message is in Resolution Center. Open App Store Connect to read it and reply.".to_string()
    } else {
        match before {
            Some(b) => format!("It was {}.", states::version_label(b)),
            None => "A new version in App Store Connect.".to_string(),
        }
    };
    Some(Notice { title, body })
}

fn build_notice(prev: &AppSnapshot, next: &AppSnapshot) -> Option<Notice> {
    let b = next.latest_build()?;
    let before = prev.builds.iter().find(|p| p.id == b.id).map(|p| p.processing_state.as_str());
    // Only the end of processing is news (the upload itself the owner just did);
    // a build first seen already processed still counts, as polls are 30 min apart.
    let finished = matches!(b.processing_state.as_str(), "VALID" | "FAILED" | "INVALID");
    if !finished || before == Some(b.processing_state.as_str()) {
        return None;
    }
    let version = b.marketing_version.as_deref().map(|m| format!(" ({m})")).unwrap_or_default();
    let state = states::build_state_label(&b.processing_state, b.expired);
    Some(Notice {
        title: format!("App Store · {} build {}{version} is {state}", next.app.name, b.number),
        body: if b.processing_state == "VALID" {
            "It can now go to TestFlight or be submitted for review.".into()
        } else {
            "Apple could not process it. App Store Connect has the details.".into()
        },
    })
}

#[cfg(test)]
#[path = "changes_tests.rs"]
mod tests;
