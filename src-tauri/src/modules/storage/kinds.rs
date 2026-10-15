//! What the scanner looks for (pure). A *kind* recognises a folder or file
//! during the walk and records it as a finding; `rules` later decides which
//! findings become recommendations. Paths here are relative to the home
//! folder with `/` separators.

/// Marker files seen in a folder, as bit flags.
pub const PACKAGE_JSON: u8 = 1;
pub const CARGO_TOML: u8 = 2;
pub const GIT: u8 = 4;
pub const GRADLE: u8 = 8;

/// Folders that are never recommended, trashed or scripted, nor anything in
/// them: personal files, mail, keys, Claude's own settings. Dossier's own data
/// folder joins them in [`never_touch`].
const NEVER_TOUCH: &[&str] = &[
    "Documents",
    "Desktop",
    "Pictures",
    "Movies",
    "Music",
    ".ssh",
    ".gnupg",
    ".claude",
    "Library/Mail",
    "Library/Messages",
    "Library/Keychains",
    "Library/Photos",
    "Library/Mobile Documents",
    "Library/CloudStorage",
];

/// Every never-touch folder: [`NEVER_TOUCH`] and Dossier's data folder.
pub fn never_touch() -> impl Iterator<Item = &'static str> {
    NEVER_TOUCH.iter().copied().chain(std::iter::once(crate::core::app_id::home_dirs().support.as_str()))
}

/// Not walked at all: iCloud and cloud-drive placeholders report sizes for
/// files that are not on this disk.
pub const SKIP: &[&str] = &["Library/Mobile Documents", "Library/CloudStorage"];

/// A file this big is listed as a large file when nothing else claims it.
pub const LARGE_FILE: u64 = 1 << 30;
pub const LARGE_FILE_KIND: &str = "large_file";
/// Children of a `ChildrenOf` folder smaller than this are not recorded.
pub const MIN_CHILD_FINDING: u64 = 1 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Matcher {
    /// These exact folders.
    Paths(&'static [&'static str]),
    /// Every child (folder or file) of these folders.
    ChildrenOf(&'static [&'static str]),
    /// A folder with one of these names whose parent has the marker file.
    Named { names: &'static [&'static str], marker: u8 },
    /// Dossier's agent cache folder (its path holds the bundle identifier).
    AgentCache,
    /// Chrome's old update copies, outside home (`chrome_clones`). The walk
    /// never matches them; the scan adds them after it.
    ChromeClones,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kind {
    pub id: &'static str,
    pub matcher: Matcher,
    /// Other kinds may be found inside this one (worktrees hold projects).
    pub nests: bool,
}

const fn paths(id: &'static str, p: &'static [&'static str]) -> Kind {
    Kind { id, matcher: Matcher::Paths(p), nests: false }
}

pub const KINDS: &[Kind] = &[
    paths("npm_cache", &[".npm/_cacache"]),
    paths("pnpm_store", &["Library/pnpm/store", ".local/share/pnpm/store", ".pnpm-store"]),
    paths("homebrew_cache", &["Library/Caches/Homebrew"]),
    paths("xcode_derived", &["Library/Developer/Xcode/DerivedData"]),
    paths(
        "dev_caches",
        &[
            "Library/Caches/ms-playwright",
            "Library/Caches/node-gyp",
            "Library/Caches/Yarn",
            "Library/Caches/typescript",
            "Library/Caches/go-build",
            "Library/Caches/JetBrains",
            "Library/Caches/Cypress",
            "Library/Caches/CocoaPods",
            "Library/Caches/org.swift.swiftpm",
            "Library/Caches/com.apple.dt.Xcode",
            "Library/Developer/CoreSimulator/Caches",
            ".bun/install/cache",
        ],
    ),
    paths("gradle_caches", &[".gradle/caches", ".gradle/wrapper/dists"]),
    paths(
        "py_js_caches",
        &[".cache/uv", ".cache/pip", "Library/Caches/pip", "Library/Caches/pypoetry", ".cache/puppeteer"],
    ),
    paths("cargo_cache", &[".cargo/registry/cache", ".cargo/registry/src", ".cargo/git/checkouts"]),
    Kind { id: "dossier_agent_cache", matcher: Matcher::AgentCache, nests: false },
    paths("android_emulator", &["Library/Android/sdk/system-images", ".android/avd"]),
    Kind { id: "xcode_archives", matcher: Matcher::ChildrenOf(&["Library/Developer/Xcode/Archives"]), nests: false },
    Kind {
        id: "device_support",
        matcher: Matcher::ChildrenOf(&[
            "Library/Developer/Xcode/iOS DeviceSupport",
            "Library/Developer/Xcode/watchOS DeviceSupport",
        ]),
        nests: false,
    },
    paths("simulator_devices", &["Library/Developer/CoreSimulator/Devices"]),
    paths("ai_models", &[".ollama/models", ".lmstudio/models", ".cache/lm-studio/models", ".cache/huggingface/hub", "Library/Application Support/Google/Chrome/OptGuideOnDeviceModel"]),
    Kind { id: "downloads", matcher: Matcher::ChildrenOf(&["Downloads"]), nests: false },
    Kind { id: "worktree", matcher: Matcher::ChildrenOf(&["worktrees"]), nests: true },
    Kind { id: "node_modules", matcher: Matcher::Named { names: &["node_modules"], marker: PACKAGE_JSON }, nests: false },
    Kind { id: "rust_target", matcher: Matcher::Named { names: &["target"], marker: CARGO_TOML }, nests: false },
    Kind {
        id: "js_build",
        matcher: Matcher::Named { names: &[".next", ".turbo", "dist"], marker: PACKAGE_JSON },
        nests: false,
    },
    #[cfg(target_os = "macos")]
    Kind { id: super::chrome_clones::KIND, matcher: Matcher::ChromeClones, nests: false },
];

/// Marker flag for a file name seen while reading a folder.
pub fn marker_for(name: &str) -> u8 {
    match name {
        "package.json" => PACKAGE_JSON,
        "Cargo.toml" => CARGO_TOML,
        ".git" => GIT,
        "build.gradle" | "build.gradle.kts" | "settings.gradle" | "settings.gradle.kts" => GRADLE,
        _ => 0,
    }
}

/// `rel` is `root` or inside it.
pub fn within(rel: &str, root: &str) -> bool {
    rel == root || (rel.len() > root.len() && rel.starts_with(root) && rel.as_bytes()[root.len()] == b'/')
}

pub fn is_never_touch(rel: &str) -> bool {
    never_touch().any(|r| within(rel, r))
}

/// `rel` is a folder that holds never-touch data (home itself, `Library`…).
pub fn contains_never_touch(rel: &str) -> bool {
    rel.is_empty() || never_touch().any(|r| within(r, rel))
}

pub fn is_skipped(rel: &str) -> bool {
    SKIP.iter().any(|r| within(rel, r))
}

/// Projects live in visible folders. Build folders under `Library` or a
/// top-level dot folder (`.vscode/extensions`, `.nvm`, global installs) belong
/// to installed tools and are never matched by name.
pub fn in_project_area(rel: &str) -> bool {
    let top = rel.split('/').next().unwrap_or("");
    !top.is_empty() && !top.starts_with('.') && top != "Library" && top != "Applications"
}

/// The kind a folder or file at `rel` belongs to, if any. `parent_markers`
/// are the marker files in its parent folder; `inside_opaque` is true inside
/// a finding that other kinds may not nest in.
pub fn match_kind(rel: &str, name: &str, is_dir: bool, parent_markers: u8, inside_opaque: bool) -> Option<&'static Kind> {
    if inside_opaque || is_never_touch(rel) {
        return None;
    }
    let parent = rel.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
    KINDS.iter().find(|k| match k.matcher {
        Matcher::Paths(ps) => is_dir && ps.contains(&rel),
        Matcher::ChildrenOf(ps) => ps.contains(&parent),
        Matcher::AgentCache => is_dir && rel == agent_cache_rel(),
        Matcher::ChromeClones => false,
        Matcher::Named { names, marker } => {
            is_dir && names.contains(&name) && parent_markers & marker != 0 && in_project_area(rel)
        }
    })
}

/// Dossier's agent cache folder, relative to home.
pub fn agent_cache_rel() -> &'static str {
    crate::core::app_id::home_dirs().agent_cache.as_str()
}

pub fn kind(id: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_paths_and_children() {
        assert_eq!(match_kind(".npm/_cacache", "_cacache", true, 0, false).map(|k| k.id), Some("npm_cache"));
        assert!(match_kind(".npm", ".npm", true, 0, false).is_none());
        assert!(match_kind(".npm/_cacache", "_cacache", false, 0, false).is_none(), "a file never matches a folder path");
        let ds = match_kind("Library/Developer/Xcode/iOS DeviceSupport/17.5 (21F79)", "17.5 (21F79)", true, 0, false);
        assert_eq!(ds.map(|k| k.id), Some("device_support"));
        assert_eq!(match_kind("Downloads/big.dmg", "big.dmg", false, 0, false).map(|k| k.id), Some("downloads"));
        assert_eq!(match_kind("worktrees/dossier-x", "dossier-x", true, 0, false).map(|k| k.id), Some("worktree"));
    }

    #[test]
    fn named_needs_marker_and_project_area() {
        let nm = |rel: &str, m: u8| match_kind(rel, rel.rsplit('/').next().unwrap(), true, m, false).map(|k| k.id);
        assert_eq!(nm("notes-app/node_modules", PACKAGE_JSON), Some("node_modules"));
        assert_eq!(nm("notes-app/node_modules", 0), None);
        assert_eq!(nm("dossier/src-tauri/target", CARGO_TOML), Some("rust_target"));
        assert_eq!(nm("dossier/src-tauri/target", PACKAGE_JSON), None);
        assert_eq!(nm("worktrees/notes-app-x/.next", PACKAGE_JSON), Some("js_build"));
        assert_eq!(nm(".vscode/extensions/foo/node_modules", PACKAGE_JSON), None, "installed tools are not projects");
        assert_eq!(nm("Library/Application Support/Code/node_modules", PACKAGE_JSON), None);
        assert_eq!(nm(".nvm/versions/node/v22/lib/node_modules", PACKAGE_JSON), None);
    }

    #[test]
    fn never_touch_and_opaque_block_matches() {
        assert!(match_kind("Desktop/app/node_modules", "node_modules", true, PACKAGE_JSON, false).is_none());
        assert!(match_kind("Documents/x/target", "target", true, CARGO_TOML, false).is_none());
        assert!(match_kind("notes-app/node_modules/a/dist", "dist", true, PACKAGE_JSON, true).is_none());
        assert!(is_never_touch(".ssh"));
        let support = &crate::core::app_id::home_dirs().support;
        assert!(is_never_touch(&format!("{support}/dossier.sqlite3")));
        assert!(!is_never_touch("Library/Application Support"));
        assert!(contains_never_touch("Library"));
        assert!(contains_never_touch(""));
        assert!(!contains_never_touch("Library/Caches"));
    }

    #[test]
    fn within_is_component_wise() {
        assert!(within("Documents/a", "Documents"));
        assert!(within("Documents", "Documents"));
        assert!(!within("Documents-old", "Documents"));
        assert!(is_skipped("Library/Mobile Documents/com~apple~CloudDocs"));
        assert!(!is_skipped("Library/Mobile"));
    }

    #[test]
    fn markers() {
        assert_eq!(marker_for("Cargo.toml"), CARGO_TOML);
        assert_eq!(marker_for("build.gradle.kts"), GRADLE);
        assert_eq!(marker_for("README.md"), 0);
    }
}
