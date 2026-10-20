//! Apple's state codes as plain labels, and the version arithmetic for
//! "next build should bump MARKETING_VERSION". Pure.
//!
//! Versions carry `appStoreState` (older, still sent) and `appVersionState`
//! (newer); the parser prefers the latter, and both vocabularies map here.

use super::model::Tone;

/// Plain label for an App Store version state.
pub fn version_label(state: &str) -> String {
    let label = match state {
        "PREPARE_FOR_SUBMISSION" => "Prepare for Submission",
        "READY_FOR_REVIEW" => "Ready for Review",
        "WAITING_FOR_REVIEW" => "Waiting for Review",
        "IN_REVIEW" => "In Review",
        "WAITING_FOR_EXPORT_COMPLIANCE" => "Waiting for Export Compliance",
        "PENDING_CONTRACT" => "Pending Contract",
        "PENDING_DEVELOPER_RELEASE" => "Pending Developer Release",
        "PENDING_APPLE_RELEASE" => "Pending Apple Release",
        "PROCESSING_FOR_APP_STORE" | "PROCESSING_FOR_DISTRIBUTION" => "Processing for Distribution",
        "ACCEPTED" => "Accepted",
        "READY_FOR_SALE" | "READY_FOR_DISTRIBUTION" => "Ready for Distribution",
        "PREORDER_READY_FOR_SALE" => "Ready for Pre-Order",
        "REJECTED" => "Rejected",
        "METADATA_REJECTED" => "Metadata Rejected",
        "INVALID_BINARY" => "Invalid Binary",
        "DEVELOPER_REJECTED" => "Developer Rejected",
        "REMOVED_FROM_SALE" => "Removed from Sale",
        "DEVELOPER_REMOVED_FROM_SALE" => "Developer Removed from Sale",
        "REPLACED_WITH_NEW_VERSION" => "Replaced with New Version",
        "NOT_APPLICABLE" => "Not Applicable",
        other => return title_case(other),
    };
    label.to_string()
}

/// `SOME_NEW_STATE` → `Some New State`, for codes Apple adds later.
pub fn title_case(code: &str) -> String {
    code.split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let lower = w.to_lowercase();
            let mut chars = lower.chars();
            chars.next().map(|c| c.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Apple approved this version (it is live or waiting only on a release).
pub fn is_approved(state: &str) -> bool {
    matches!(
        state,
        "PENDING_DEVELOPER_RELEASE"
            | "PENDING_APPLE_RELEASE"
            | "ACCEPTED"
            | "PROCESSING_FOR_APP_STORE"
            | "PROCESSING_FOR_DISTRIBUTION"
            | "READY_FOR_SALE"
            | "READY_FOR_DISTRIBUTION"
            | "PREORDER_READY_FOR_SALE"
    )
}

pub fn is_live(state: &str) -> bool {
    matches!(state, "READY_FOR_SALE" | "READY_FOR_DISTRIBUTION" | "PREORDER_READY_FOR_SALE")
}

/// Rejected by App Review; the reason is in Resolution Center.
pub fn is_rejected(state: &str) -> bool {
    matches!(state, "REJECTED" | "METADATA_REJECTED" | "INVALID_BINARY")
}

pub fn version_tone(state: &str) -> Tone {
    match state {
        s if is_rejected(s) => Tone::Failed,
        "PREPARE_FOR_SUBMISSION" | "PENDING_DEVELOPER_RELEASE" | "WAITING_FOR_EXPORT_COMPLIANCE" | "PENDING_CONTRACT"
        | "DEVELOPER_REJECTED" => Tone::Needs,
        s if is_approved(s) => Tone::Done,
        "READY_FOR_REVIEW" | "WAITING_FOR_REVIEW" | "IN_REVIEW" => Tone::Running,
        _ => Tone::Muted,
    }
}

/// Plain label for a build, with its number: "Build 42 · Processing".
pub fn build_label(number: &str, processing_state: &str, expired: bool) -> String {
    format!("Build {number} · {}", build_state_label(processing_state, expired))
}

pub fn build_state_label(processing_state: &str, expired: bool) -> String {
    if expired {
        return "Expired".into();
    }
    match processing_state {
        "PROCESSING" => "Processing".into(),
        "VALID" => "Ready".into(),
        "FAILED" => "Processing Failed".into(),
        "INVALID" => "Invalid".into(),
        other => title_case(other),
    }
}

pub fn build_tone(processing_state: &str, expired: bool) -> Tone {
    match processing_state {
        _ if expired => Tone::Muted,
        "PROCESSING" => Tone::Running,
        "VALID" => Tone::Done,
        "FAILED" | "INVALID" => Tone::Failed,
        _ => Tone::Muted,
    }
}

/// The next minor marketing version, keeping the number of components (at
/// least two): 1.5 → 1.6, 1.5.2 → 1.6.0, 1.9 → 1.10, 2 → 2.1. `None` when the
/// version is not dotted numbers.
pub fn next_minor(version: &str) -> Option<String> {
    let parts: Vec<u64> = version.trim().split('.').map(|p| p.parse::<u64>().ok()).collect::<Option<_>>()?;
    let major = *parts.first()?;
    let minor = parts.get(1).copied().unwrap_or(0).checked_add(1)?;
    let mut next = vec![major, minor];
    next.extend(std::iter::repeat(0).take(parts.len().saturating_sub(2)));
    Some(next.iter().map(u64::to_string).collect::<Vec<_>>().join("."))
}

#[cfg(test)]
#[path = "states_tests.rs"]
mod tests;
