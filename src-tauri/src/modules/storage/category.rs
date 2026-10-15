//! Which category a folder belongs to (pure), for the treemap's colours.
//! A folder inherits its parent's category unless its own path or contents
//! say otherwise.

use super::kinds::{self, CARGO_TOML, GIT, GRADLE, PACKAGE_JSON};
use super::model::Category;

/// Dossier's own folders (named by its bundle identifier).
fn dossier_dirs() -> [&'static str; 3] {
    let d = crate::core::app_id::home_dirs();
    [d.caches.as_str(), d.support.as_str(), d.logs.as_str()]
}

const DOCUMENTS: &[&str] = &[
    "Documents",
    "Desktop",
    "Downloads",
    "Pictures",
    "Movies",
    "Music",
    "Public",
    "Library/Mail",
    "Library/Messages",
    "Library/Photos",
    "Library/Mobile Documents",
    "Library/CloudStorage",
];

const AI_MODELS: &[&str] = &[".ollama", ".lmstudio", ".cache/lm-studio", ".cache/huggingface", ".cache/torch", "Library/Application Support/Google/Chrome/OptGuideOnDeviceModel"];

const SDKS: &[&str] = &["Library/Developer", "Library/Android", ".android"];

const PACKAGE_CACHES: &[&str] = &[
    ".npm",
    ".pnpm-store",
    "Library/pnpm",
    ".local/share/pnpm",
    ".cargo",
    ".gradle",
    ".m2",
    ".cache",
    ".bun",
    ".yarn",
    ".cocoapods",
    ".pub-cache",
    "go/pkg",
    "Library/Caches",
];

const BUILD_NAMES: &[&str] = &["node_modules", ".next", ".turbo", "DerivedData"];

const CODE_ROOTS: &[&str] = &["worktrees"];

fn under(rel: &str, roots: &[&str]) -> bool {
    roots.iter().any(|r| kinds::within(rel, r))
}

/// Build output by name: always for `node_modules` and friends, and for
/// `target`/`dist`/`build` only when the parent is a project that makes them.
fn is_build_dir(name: &str, parent_markers: u8) -> bool {
    BUILD_NAMES.contains(&name)
        || (name == "target" && parent_markers & CARGO_TOML != 0)
        || (name == "dist" && parent_markers & PACKAGE_JSON != 0)
        || (name == "build" && parent_markers & GRADLE != 0)
}

/// The category for the folder at `rel` (relative to home). `own_markers` are
/// the marker files inside it and `parent_markers` those beside it.
pub fn classify(rel: &str, name: &str, parent: Category, own_markers: u8, parent_markers: u8) -> Category {
    // Specific places first; the longest, most specific lists win.
    if under(rel, &dossier_dirs()) {
        return Category::Dossier;
    }
    if is_build_dir(name, parent_markers) {
        return Category::BuildOutput;
    }
    if under(rel, AI_MODELS) {
        return Category::AiModels;
    }
    if under(rel, SDKS) {
        return Category::Sdks;
    }
    if under(rel, PACKAGE_CACHES) {
        return Category::PackageCaches;
    }
    let is_project = own_markers & (GIT | PACKAGE_JSON | CARGO_TOML | GRADLE) != 0;
    if under(rel, CODE_ROOTS) || (is_project && matches!(parent, Category::Documents | Category::DevTools)) {
        return Category::Code;
    }
    if under(rel, DOCUMENTS) {
        return Category::Documents;
    }
    if rel.contains('/') {
        parent
    } else {
        Category::DevTools
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn top(rel: &str, own: u8) -> Category {
        classify(rel, rel, Category::DevTools, own, 0)
    }

    #[test]
    fn top_level_folders() {
        assert_eq!(top("Documents", 0), Category::Documents);
        assert_eq!(top(".npm", 0), Category::PackageCaches);
        assert_eq!(top(".ollama", 0), Category::AiModels);
        assert_eq!(top(".android", 0), Category::Sdks);
        assert_eq!(top("notes-app", GIT | PACKAGE_JSON), Category::Code);
        assert_eq!(top("worktrees", 0), Category::Code);
        assert_eq!(top(".vscode", 0), Category::DevTools);
        assert_eq!(top("Library", 0), Category::DevTools);
    }

    #[test]
    fn nested_folders() {
        let c = |rel: &str, parent: Category, own: u8, pm: u8| {
            classify(rel, rel.rsplit('/').next().unwrap_or(rel), parent, own, pm)
        };
        assert_eq!(c("Library/Developer/Xcode", Category::DevTools, 0, 0), Category::Sdks);
        assert_eq!(c("Library/Developer/Xcode/DerivedData", Category::Sdks, 0, 0), Category::BuildOutput);
        assert_eq!(c("Library/Caches/Homebrew", Category::DevTools, 0, 0), Category::PackageCaches);
        let agent_cache = &crate::core::app_id::home_dirs().agent_cache;
        assert_eq!(c(agent_cache.as_str(), Category::PackageCaches, 0, 0), Category::Dossier);
        assert_eq!(c("dossier/src-tauri/target", Category::Code, 0, CARGO_TOML), Category::BuildOutput);
        assert_eq!(c("dossier/src-tauri/target", Category::Code, 0, 0), Category::Code, "target without Cargo.toml");
        assert_eq!(c("notes-app/node_modules", Category::Code, 0, PACKAGE_JSON), Category::BuildOutput);
        assert_eq!(c("Desktop/atlas", Category::Documents, GIT, 0), Category::Code, "code on the Desktop");
        assert_eq!(c("Desktop/photos", Category::Documents, 0, 0), Category::Documents);
        assert_eq!(c(".cargo/git/checkouts/x", Category::PackageCaches, GIT, 0), Category::PackageCaches);
        assert_eq!(c("notes-app/src", Category::Code, 0, PACKAGE_JSON), Category::Code);
    }
}
