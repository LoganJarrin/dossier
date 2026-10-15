//! The last check before Dossier moves or removes anything (pure, plus a
//! small on-disk check). A path is accepted only when it is the item's own
//! kind of folder, strictly inside home, nowhere near never-touch data and
//! not one the owner cleans up by hand. Review items reach here only after
//! the owner ticked them and confirmed.

use std::path::Path;

use super::kinds::{self, Matcher, CARGO_TOML, PACKAGE_JSON};
use super::model::Action;
use super::rules::Rule;
use super::tools;

fn rel_of<'a>(path: &'a str, home: &str) -> Option<&'a str> {
    path.strip_prefix(home).and_then(|r| r.strip_prefix('/')).filter(|r| !r.is_empty())
}

/// Whether `rule` may move or remove `path`. Errors are sentences for the owner.
pub fn check(path: &str, home: &str, rule: &Rule) -> Result<(), String> {
    if !matches!(rule.action(), Action::Trash | Action::Worktree) {
        return Err(format!("{} is not moved to the Trash folder by folder.", rule.title));
    }
    if !path.starts_with('/') || path.ends_with('/') || path.contains("//") {
        return Err("That path is not a plain absolute path.".into());
    }
    if path.split('/').any(|c| c == ".." || c == ".") {
        return Err("That path contains '.' or '..'.".into());
    }
    let Some(rel) = rel_of(path, home) else {
        return Err("Dossier only cleans up inside your home folder.".into());
    };
    if kinds::is_never_touch(rel) || kinds::contains_never_touch(rel) {
        return Err("That folder holds personal or app data Dossier never touches.".into());
    }
    if tools::is_manual(path, home) {
        return Err(format!("{path} is cleaned up by hand; see the note in the script."));
    }
    let Some(kind) = kinds::kind(rule.kind) else {
        return Err("That item has no known location.".into());
    };
    let parent = rel.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
    let name = rel.rsplit('/').next().unwrap_or(rel);
    let allowed = match kind.matcher {
        Matcher::Paths(ps) => ps.contains(&rel),
        Matcher::ChildrenOf(ps) => ps.contains(&parent),
        Matcher::AgentCache => rel == kinds::agent_cache_rel(),
        // Deleted only by `chrome_clones`, which checks its own folder.
        Matcher::ChromeClones => false,
        Matcher::Named { names, .. } => names.contains(&name) && kinds::in_project_area(rel),
    };
    if allowed {
        Ok(())
    } else {
        Err(format!("{} is outside the folders {} may clean.", path, rule.title))
    }
}

/// On-disk half of the check: the path exists, is not a symlink, has no
/// symlinked parent, and a build folder still sits beside its project file.
pub fn check_disk(path: &str, rule: &Rule) -> Result<(), String> {
    let p = Path::new(path);
    let meta = std::fs::symlink_metadata(p).map_err(|_| format!("{path} no longer exists."))?;
    if meta.file_type().is_symlink() {
        return Err(format!("{path} is a symbolic link, so Dossier leaves it alone."));
    }
    let canon = std::fs::canonicalize(p).map_err(|e| format!("Could not resolve {path}: {e}"))?;
    if canon != p {
        return Err(format!("{path} goes through a symbolic link, so Dossier leaves it alone."));
    }
    if let Some(Matcher::Named { marker, .. }) = kinds::kind(rule.kind).map(|k| k.matcher) {
        let parent = p.parent().ok_or_else(|| "That folder has no parent.".to_string())?;
        let has = |f: &str| parent.join(f).is_file();
        let ok = (marker & PACKAGE_JSON != 0 && has("package.json")) || (marker & CARGO_TOML != 0 && has("Cargo.toml"));
        if !ok {
            return Err(format!("{path} no longer sits beside its project file."));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::storage::rules::find;

    const HOME: &str = "/Users/o";

    fn ok(rule: &str, path: &str) -> bool {
        check(path, HOME, find(rule).unwrap()).is_ok()
    }

    #[test]
    fn accepts_the_rule_s_own_folders() {
        assert!(ok("xcode_derived", "/Users/o/Library/Developer/Xcode/DerivedData"));
        assert!(ok("dev_caches", "/Users/o/Library/Caches/ms-playwright"));
        assert!(ok("rust_target_idle", "/Users/o/drone-tracker/target"));
        assert!(ok("js_build_idle", "/Users/o/worktrees/notes-app-x/apps/web/.next"));
        assert!(ok("agent_worktrees", "/Users/o/worktrees/dossier-x"));
        assert!(ok("dossier_agent_cache", &format!("{HOME}/{}", kinds::agent_cache_rel())));
        // Review items, once ticked and confirmed.
        assert!(ok("ai_models", "/Users/o/.cache/huggingface/hub"));
        assert!(ok("old_downloads", "/Users/o/Downloads/x.dmg"));
        assert!(ok("merged_worktrees", "/Users/o/worktrees/feat-x"));
    }

    #[test]
    fn refuses_everything_else() {
        assert!(!ok("xcode_derived", "/Users/o/Library/Developer/Xcode"), "a parent of the allowed folder");
        assert!(!ok("xcode_derived", "/Users/o/Library/Developer/Xcode/DerivedData/../../.."));
        assert!(!ok("xcode_derived", "/Users/o/Library/Developer/Xcode/DerivedData/"));
        assert!(!ok("dev_caches", "/Users/o/Library/Caches"));
        assert!(!ok("rust_target_idle", "/Users/o/Documents/x/target"), "never-touch wins");
        assert!(!ok("rust_target_idle", "/Users/o/.rustup/target"), "not a project area");
        assert!(!ok("rust_target_idle", "/Users/o/drone-tracker/src"), "wrong name");
        assert!(!ok("rust_target_idle", "/Users/other/drone-tracker/target"), "another home");
        assert!(!ok("rust_target_idle", "/Users/o"), "home itself");
        assert!(!ok("agent_worktrees", "/Users/o/worktrees"), "the worktrees folder itself");
        assert!(!ok("agent_worktrees", "/Users/o/worktrees/a/b"));
        assert!(!ok("npm_cache", "/Users/o/.npm/_cacache"), "tool commands are not trashed");
        assert!(!ok("ai_models", "/Users/o/.ollama/models"), "Ollama is cleaned up by hand");
        assert!(!ok("large_files", "/Users/o/big.iso"), "large files are checked by hand");
        assert!(!ok("old_downloads", "/Users/o/Downloads"), "the Downloads folder itself");
        assert!(!ok("dev_caches", "relative/path"));
    }

    #[test]
    fn disk_check_refuses_symlinks_and_missing_paths() {
        let base = std::env::temp_dir().join(format!("dossier-guard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let proj = base.join("proj");
        std::fs::create_dir_all(proj.join("target")).unwrap();
        let base = std::fs::canonicalize(&base).unwrap();
        let proj = base.join("proj");
        let rule = find("rust_target_idle").unwrap();
        let target = proj.join("target");
        let t = target.to_str().unwrap();
        assert!(check_disk(t, rule).is_err(), "no Cargo.toml beside it");
        std::fs::write(proj.join("Cargo.toml"), "[package]").unwrap();
        assert!(check_disk(t, rule).is_ok());
        assert!(check_disk(base.join("missing").to_str().unwrap(), rule).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&proj, base.join("link")).unwrap();
            assert!(check_disk(base.join("link/target").to_str().unwrap(), rule).is_err());
            assert!(check_disk(base.join("link").to_str().unwrap(), rule).is_err());
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
