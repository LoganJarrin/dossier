//! Types shared by the scanner, the rule catalog and the commands. Everything
//! that reaches the webview is camelCase; the tree and findings are also the
//! JSON stored in `storage_scans`.

use serde::{Deserialize, Serialize};

/// What a folder is for, used to colour the treemap and group the legend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum Category {
    Documents,
    Code,
    DevTools,
    Sdks,
    AiModels,
    PackageCaches,
    BuildOutput,
    Dossier,
}

/// How sure Dossier is that removing something is harmless.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum Tier {
    /// Regenerable: a tool rebuilds or downloads it again on demand.
    Safe,
    /// Probably fine, but only the owner knows (models, archives, old downloads).
    Review,
}

/// What "Clean up" does for a recommendation. Review items run only when
/// the owner ticks them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    /// Move each path to the macOS Trash.
    Trash,
    /// Run `git worktree remove` for each path.
    Worktree,
    /// Run the rule's allowlisted tool command (`tools::RULE_TOOLS`).
    Command,
    /// Delete each path for good (only Chrome's old update copies; the Trash would not free them).
    Delete,
    /// The owner cleans it up by hand; Dossier only reveals and scripts it.
    Manual,
}

/// One node of the size tree. Depth is limited and small children are merged
/// into an `other` node, so the tree stays a few thousand nodes at most.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TreeNode {
    pub name: String,
    /// Absolute path; for an `other` node, the parent's path.
    pub path: String,
    /// Allocated bytes (blocks × 512), each inode counted once.
    pub bytes: u64,
    pub files: u64,
    pub category: Category,
    /// Newest modification time inside, as Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub newest: Option<i64>,
    #[serde(default)]
    pub is_dir: bool,
    /// A merged bucket of small children and loose files.
    #[serde(default, skip_serializing_if = "is_false")]
    pub other: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<TreeNode>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Git facts about a folder under `~/worktrees`, gathered after the walk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeMeta {
    /// The original checkout the worktree belongs to.
    pub repo: String,
    pub branch: Option<String>,
    /// HEAD is contained in the default branch, or its Dossier PR was merged.
    pub merged: bool,
    pub dirty: bool,
}

/// A folder or file the catalog recognised during the walk. Recommendations
/// are derived from findings at view time, so "idle for 30 days" stays true
/// to today rather than to the day of the scan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    /// The matcher that found it (`npm_cache`, `node_modules`, `worktree`…).
    pub kind: String,
    pub path: String,
    pub bytes: u64,
    pub files: u64,
    /// Newest modification time inside, as Unix seconds.
    pub newest: Option<i64>,
    /// For build output and dependencies: the newest source change in the
    /// project that owns it (build folders and `.git` excluded).
    #[serde(default)]
    pub project_newest: Option<i64>,
    #[serde(default)]
    pub worktree: Option<WorktreeMeta>,
}

/// Disk totals from statvfs for the volume holding the home folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Disk {
    pub total: u64,
    pub free: u64,
    pub used: u64,
}

/// Live progress while a scan runs (`storage://progress`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "storage://progress")]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub bytes: u64,
    pub files: u64,
    pub dirs: u64,
    /// The folder being read, as `~/…`.
    pub current: String,
}

/// Everything a finished walk produced.
#[derive(Debug, Clone, PartialEq)]
pub struct ScanResult {
    pub tree: TreeNode,
    pub findings: Vec<Finding>,
    pub files: u64,
    pub unreadable: u64,
}

/// The cached scan's summary row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ScanInfo {
    pub started_at: String,
    pub finished_at: String,
    pub bytes: u64,
    pub files: u64,
    pub unreadable: u64,
}

/// One row of the Recommendations panel.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Recommendation {
    /// The rule id; one recommendation per rule.
    pub id: String,
    pub tier: Tier,
    pub category: Category,
    pub title: String,
    /// Absolute paths, largest first.
    pub paths: Vec<String>,
    pub bytes: u64,
    /// The size is an upper bound (the tool keeps what is still referenced).
    pub partial: bool,
    pub why: String,
    pub when: String,
    /// The exact shell lines the script would run for this item.
    pub command: String,
    pub action: Action,
    /// Paths a cleanup run skips because only the owner should remove them
    /// (Ollama's models, Chrome's on-device model).
    pub manual_paths: Vec<String>,
    /// Newest change among the paths (or their projects), as Unix seconds.
    pub last_used: Option<i64>,
}
