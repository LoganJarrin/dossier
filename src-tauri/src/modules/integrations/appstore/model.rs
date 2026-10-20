//! What Dossier keeps about each app: the newest App Store version, the
//! newest builds, and plain labels for their states. Serialised to the UI
//! (camelCase) and stored as JSON in `integrations_appstore_apps`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename = "AscApp")]
#[serde(rename_all = "camelCase", default)]
pub struct AppInfo {
    pub id: String,
    pub name: String,
    pub bundle_id: String,
    pub sku: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct VersionInfo {
    pub id: String,
    pub version_string: String,
    /// Raw state: `appVersionState` when Apple sends it, else `appStoreState`.
    pub state: String,
    pub platform: String,
    pub created_date: Option<String>,
    pub release_type: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct BuildInfo {
    pub id: String,
    /// The build number (`CURRENT_PROJECT_VERSION`).
    pub number: String,
    /// The marketing version from the included pre-release version, if any.
    pub marketing_version: Option<String>,
    pub uploaded_date: Option<String>,
    /// `PROCESSING`, `FAILED`, `INVALID` or `VALID`.
    pub processing_state: String,
    pub expired: bool,
}

/// Colour family of a state chip, matching the UI tokens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    /// Approved or live.
    Done,
    /// With Apple (waiting, in review, processing).
    Running,
    /// Needs the owner (prepare, developer release).
    Needs,
    /// Rejected or failed.
    Failed,
    #[default]
    Muted,
}

/// One app's latest snapshot, as the widget shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSnapshot {
    pub app: AppInfo,
    /// The newest App Store version, whatever its state.
    pub version: Option<VersionInfo>,
    pub version_label: Option<String>,
    pub version_tone: Tone,
    /// The newest version that is live, when it is not `version` itself.
    pub live_version: Option<String>,
    /// Newest build first (up to five).
    pub builds: Vec<BuildInfo>,
    pub build_label: Option<String>,
    pub build_tone: Tone,
    /// A sentence for rejected versions (Resolution Center holds Apple's message).
    pub note: Option<String>,
    pub connect_url: String,
    /// When this snapshot was taken (RFC 3339 UTC).
    pub checked_at: String,
}

impl AppSnapshot {
    pub fn latest_build(&self) -> Option<&BuildInfo> {
        self.builds.first()
    }
}
