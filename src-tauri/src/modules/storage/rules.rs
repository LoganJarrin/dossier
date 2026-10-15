//! The recommendation catalog (pure): which findings are worth removing,
//! how sure Dossier is, what regenerates them and how to remove them.

use std::collections::HashSet;

use super::model::{Action, Category, Finding, Tier};

pub const DAY: i64 = 86_400;

/// Facts a rule may need beyond the finding itself.
#[derive(Debug, Clone, Default)]
pub struct Ctx {
    /// Unix seconds.
    pub now: i64,
    /// Worktree paths of threads that are not archived.
    pub open_worktrees: HashSet<String>,
    /// Worktree paths with a run queued, starting, working or waiting.
    pub live_worktrees: HashSet<String>,
}

/// How a recommendation's paths are removed by the script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmd {
    /// One tool-native command for the whole item.
    Tool(&'static str),
    /// `mv` each path into a dated folder in the Trash.
    Trash,
    /// `git -C <repo> worktree remove <path>` for each path.
    Worktree,
    /// `rm -rf` each path (`chrome_clones` only).
    Delete,
}

pub struct Rule {
    pub id: &'static str,
    pub kind: &'static str,
    pub tier: Tier,
    pub category: Category,
    pub title: &'static str,
    pub cmd: Cmd,
    pub partial: bool,
    /// Whether "Clean up" may run it at all (large files are checked by hand).
    pub runnable: bool,
    /// For `ChildrenOf` kinds: keep this many of the newest children per folder.
    pub keep_newest: usize,
    pub why: &'static str,
    pub when: &'static str,
    pub qualifies: fn(&Finding, &Ctx) -> bool,
}

impl Rule {
    /// What "Clean up" does. Review items run only when the owner ticks them.
    pub fn action(&self) -> Action {
        if !self.runnable {
            return Action::Manual;
        }
        match self.cmd {
            Cmd::Trash => Action::Trash,
            Cmd::Worktree => Action::Worktree,
            Cmd::Delete => Action::Delete,
            Cmd::Tool(_) => Action::Command,
        }
    }
}

/// Days since the newest change in the item (or in the project that owns it).
pub fn idle_days(f: &Finding, now: i64) -> i64 {
    match f.project_newest.or(f.newest) {
        Some(t) => (now - t).max(0) / DAY,
        None => i64::MAX / DAY,
    }
}

fn always(_: &Finding, _: &Ctx) -> bool {
    true
}
fn idle_14(f: &Finding, c: &Ctx) -> bool {
    idle_days(f, c.now) >= 14
}
fn idle_30(f: &Finding, c: &Ctx) -> bool {
    idle_days(f, c.now) >= 30
}
fn idle_90(f: &Finding, c: &Ctx) -> bool {
    idle_days(f, c.now) >= 90
}
fn active_and_big(f: &Finding, c: &Ctx) -> bool {
    idle_days(f, c.now) < 14 && f.bytes >= 1 << 30
}

/// A merged, clean worktree with nothing running in it.
fn removable_worktree(f: &Finding, c: &Ctx) -> bool {
    f.worktree.as_ref().is_some_and(|w| w.merged && !w.dirty) && !c.live_worktrees.contains(&f.path)
}

/// Safe: a Dossier agent worktree whose thread is archived (or gone).
pub fn safe_worktree(f: &Finding, c: &Ctx) -> bool {
    let dossier = f.worktree.as_ref().and_then(|w| w.branch.as_deref()).is_some_and(|b| b.starts_with("dossier/"));
    dossier && removable_worktree(f, c) && !c.open_worktrees.contains(&f.path)
}

fn review_worktree(f: &Finding, c: &Ctx) -> bool {
    removable_worktree(f, c) && !safe_worktree(f, c)
}

#[allow(clippy::too_many_arguments)]
const fn rule(
    id: &'static str,
    kind: &'static str,
    tier: Tier,
    category: Category,
    title: &'static str,
    cmd: Cmd,
    why: &'static str,
    when: &'static str,
) -> Rule {
    Rule { id, kind, tier, category, title, cmd, partial: false, runnable: true, keep_newest: 0, why, when, qualifies: always }
}

#[rustfmt::skip]
pub const RULES: &[Rule] = &[
    rule("npm_cache", "npm_cache", Tier::Safe, Category::PackageCaches, "npm cache",
        Cmd::Tool("npm cache clean --force"),
        "This is npm's download cache. npm fetches anything it needs again on the next install.",
        "Clear it whenever space is tight; the next install in each project is a little slower."),
    Rule { partial: true, ..rule("pnpm_store", "pnpm_store", Tier::Safe, Category::PackageCaches, "pnpm store",
        Cmd::Tool("pnpm store prune"),
        "pnpm keeps one copy of every package version it has installed. Pruning removes the ones no project uses any more, so the space you get back may be less than the store's size.",
        "Prune it after removing projects or upgrading dependencies.") },
    rule("homebrew_cache", "homebrew_cache", Tier::Safe, Category::PackageCaches, "Homebrew cache",
        Cmd::Tool("brew cleanup -s"),
        "Homebrew keeps the downloads of every formula and cask it installed. Installed software is not affected.",
        "Clean it after a round of upgrades, or any time space is tight."),
    rule("xcode_derived", "xcode_derived", Tier::Safe, Category::BuildOutput, "Xcode DerivedData", Cmd::Trash,
        "These are Xcode's build products and indexes. Xcode rebuilds them on the next build.",
        "DerivedData rebuilds on the next Xcode build; clear it when Xcode feels stale or space is tight."),
    rule("dev_caches", "dev_caches", Tier::Safe, Category::PackageCaches, "Developer tool caches", Cmd::Trash,
        "Caches from Playwright, node-gyp, Yarn, Go, CocoaPods, SwiftPM, the iOS Simulator and others. Each tool downloads or rebuilds what it needs again.",
        "Clear them when space is tight; the first run of each tool afterwards is slower."),
    rule("gradle_caches", "gradle_caches", Tier::Safe, Category::PackageCaches, "Gradle caches", Cmd::Trash,
        "Gradle's dependency and wrapper downloads. The next Android build downloads what it needs again.",
        "Clear them when you are not about to build Android offline."),
    rule("py_js_caches", "py_js_caches", Tier::Safe, Category::PackageCaches, "uv, pip and Puppeteer caches", Cmd::Trash,
        "Python package downloads and Puppeteer's browser download. They come back on the next install.",
        "Clear them any time; nothing installed depends on them."),
    rule("cargo_cache", "cargo_cache", Tier::Safe, Category::PackageCaches, "Cargo download cache", Cmd::Trash,
        "Crates Cargo has downloaded and unpacked. Cargo fetches them again on the next build.",
        "Clear it when no Rust build is running; the next build downloads its crates again."),
    #[cfg(target_os = "macos")]
    rule("chrome_update_copies", super::chrome_clones::KIND, Tier::Safe, Category::DevTools, "Chrome update leftovers", Cmd::Delete,
        "Each time Google Chrome updates, it leaves a full copy of itself of about 1 GB in a system temporary folder and never removes the old ones. Only the newest copy can be in use, so Dossier keeps it and deletes the rest.",
        "Delete them any time. Dossier also does this once a month unless you turn it off in Settings under Storage."),
    rule("dossier_agent_cache", "dossier_agent_cache", Tier::Safe, Category::Dossier, "Dossier agent cache", Cmd::Trash,
        "The npm, pnpm, Cargo and other caches Dossier's agents use inside their sandbox. Agents fill it again as they work.",
        "Clear it when no agent is running."),
    Rule { qualifies: idle_14, ..rule("rust_target_idle", "rust_target", Tier::Safe, Category::BuildOutput,
        "Rust build output in idle projects", Cmd::Trash,
        "Cargo's target folders in projects you have not changed for two weeks. Cargo rebuilds them on the next build.",
        "Clear these once a project has gone quiet; the next build is a full rebuild.") },
    Rule { qualifies: idle_14, ..rule("js_build_idle", "js_build", Tier::Safe, Category::BuildOutput,
        "Next.js, Turbo and dist output in idle projects", Cmd::Trash,
        "Build output in projects you have not changed for two weeks. The next build or dev server recreates it.",
        "Clear these once a project has gone quiet.") },
    Rule { qualifies: safe_worktree, ..rule("agent_worktrees", "worktree", Tier::Safe, Category::Code,
        "Merged agent worktrees", Cmd::Worktree,
        "Worktrees of archived Dossier threads whose branch is merged and which have no uncommitted changes. The branch and its commits stay in the repository.",
        "Remove them once a thread's work is merged.") },
    rule("android_emulator", "android_emulator", Tier::Review, Category::Sdks, "Android emulator images and devices", Cmd::Trash,
        "System images and virtual devices for the Android emulator. Android Studio downloads images again from the SDK Manager, but each virtual device's data is lost.",
        "Remove them when you have not used the emulator for a while, or keep only the newest image."),
    Rule { keep_newest: 2, ..rule("xcode_archives", "xcode_archives", Tier::Review, Category::Sdks, "Old Xcode archives", Cmd::Trash,
        "Archives are the builds you uploaded to App Store Connect. The newest two are kept; older ones are only needed to symbolicate crash reports from those builds.",
        "Remove archives of versions nobody runs any more.") },
    Rule { keep_newest: 2, ..rule("device_support", "device_support", Tier::Review, Category::Sdks, "Old iOS device support", Cmd::Trash,
        "Debug symbols Xcode copied from each iOS version you connected. The newest two are kept; Xcode copies the others again if you connect a device on that version.",
        "Remove them after updating your iPhone to a new iOS version.") },
    Rule { partial: true, ..rule("simulator_devices", "simulator_devices", Tier::Review, Category::Sdks, "Unavailable iOS simulators",
        Cmd::Tool("xcrun simctl delete unavailable"),
        "Simulators for iOS versions this Xcode no longer has. The command only deletes those, so the space you get back may be less than this.",
        "Run it after each Xcode update.") },
    rule("ai_models", "ai_models", Tier::Review, Category::AiModels, "Local AI models", Cmd::Trash,
        "Models downloaded for Ollama, LM Studio or Hugging Face. They download again when you next use them, which can take a while.",
        "Remove models you have not used in a month."),
    Rule { qualifies: idle_30, ..rule("node_modules_idle", "node_modules", Tier::Review, Category::BuildOutput,
        "node_modules in idle projects", Cmd::Trash,
        "Installed dependencies in projects you have not changed for a month. A package install brings them back.",
        "Remove them once a project has been idle for a month.") },
    Rule { qualifies: idle_90, ..rule("old_downloads", "downloads", Tier::Review, Category::Documents,
        "Downloads older than 90 days", Cmd::Trash,
        "Files in Downloads that have not changed for three months, such as installers and archives.",
        "Look through them when space is tight and keep what you still need.") },
    Rule { runnable: false, ..rule("large_files", "large_file", Tier::Review, Category::DevTools, "Large files", Cmd::Trash,
        "Files over 1 GB that no other item covers, such as disk images, videos and exports.",
        "Check whether you still need them.") },
    Rule { qualifies: active_and_big, ..rule("rust_target_active", "rust_target", Tier::Review, Category::BuildOutput,
        "Rust build output in active projects", Cmd::Trash,
        "Cargo's target folders in projects you changed in the last two weeks. Cargo rebuilds them, but the next build is a full rebuild that takes several minutes.",
        "Clear one when space is critical or after switching toolchains.") },
    Rule { qualifies: review_worktree, ..rule("merged_worktrees", "worktree", Tier::Review, Category::Code,
        "Other merged worktrees", Cmd::Worktree,
        "Worktrees whose branch is merged and which have no uncommitted changes, but which are not archived Dossier threads.",
        "Remove them once you are done with the branch.") },
];

pub fn find(id: &str) -> Option<&'static Rule> {
    RULES.iter().find(|r| r.id == id)
}

#[cfg(test)]
#[path = "rules_tests.rs"]
mod tests;
