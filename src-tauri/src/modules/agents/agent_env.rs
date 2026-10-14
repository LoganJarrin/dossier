//! Environment for every agent run: tool caches go to one Dossier-owned folder
//! (`~/Library/Caches/<bundle id>/agent-cache/`, the only cache
//! folder the sandbox lets agents write), telemetry and auto-updates are off,
//! and shell history is not kept. Pure apart from `ensure_cache_root`.
//!
//! Not redirected on purpose: `CARGO_TARGET_DIR` (builds stay in the
//! worktree's own `target/`), `RUSTUP_HOME` (the owner's toolchains are read
//! in place; a missing toolchain cannot be installed from a run),
//! `XDG_CONFIG_HOME` (git and other tools read their config there).

use std::path::{Path, PathBuf};

pub fn cache_root(home: &Path) -> PathBuf {
    home.join(&crate::core::app_id::home_dirs().agent_cache)
}

/// `(variable, sub-folder of the cache root)` for every redirected cache.
const CACHE_DIRS: &[(&str, &str)] = &[
    // npm: package cache, and its logs (logs-dir defaults to <cache>/_logs).
    ("npm_config_cache", "npm"),
    // pnpm: content-addressed store, metadata cache and state.
    ("npm_config_store_dir", "pnpm/store"),
    ("PNPM_STORE_DIR", "pnpm/store"),
    ("npm_config_cache_dir", "pnpm/cache"),
    ("npm_config_state_dir", "pnpm/state"),
    // Yarn classic cache and Yarn Berry's global folder.
    ("YARN_CACHE_FOLDER", "yarn/cache"),
    ("YARN_GLOBAL_FOLDER", "yarn/berry"),
    ("BUN_INSTALL_CACHE_DIR", "bun"),
    ("COREPACK_HOME", "corepack"),
    ("DENO_DIR", "deno"),
    ("PIP_CACHE_DIR", "pip"),
    ("UV_CACHE_DIR", "uv"),
    // Generic XDG caches, state and data (tools without their own variable).
    ("XDG_CACHE_HOME", "xdg/cache"),
    ("XDG_STATE_HOME", "xdg/state"),
    ("XDG_DATA_HOME", "xdg/data"),
    ("GOCACHE", "go/build"),
    ("GOMODCACHE", "go/mod"),
    ("GOPATH", "go/path"),
    // Cargo's registry index, crate downloads and git checkouts. The owner's
    // ~/.cargo stays read-only (its bin/ proxies are still on PATH); the
    // first build in the shared cache downloads crates once, and
    // ~/.cargo/config.toml is not read.
    ("CARGO_HOME", "cargo"),
    ("TURBO_CACHE_DIR", "turbo"),
    ("GRADLE_USER_HOME", "gradle"),
    ("HOMEBREW_CACHE", "homebrew"),
];

/// Fixed values: no telemetry, update checks or shell history.
const FIXED: &[(&str, &str)] = &[
    ("NEXT_TELEMETRY_DISABLED", "1"),
    ("TURBO_TELEMETRY_DISABLED", "1"),
    ("HOMEBREW_NO_AUTO_UPDATE", "1"),
    ("npm_config_update_notifier", "false"),
    ("HISTFILE", "/dev/null"),
];

/// Every variable Dossier sets for a run, given the cache root.
pub fn agent_env(cache_root: &Path) -> Vec<(String, String)> {
    let dirs = CACHE_DIRS.iter().map(|(k, sub)| (k.to_string(), cache_root.join(sub).to_string_lossy().to_string()));
    let fixed = FIXED.iter().map(|(k, v)| (k.to_string(), v.to_string()));
    dirs.chain(fixed).collect()
}

/// Create the cache root (owner-only) if it is missing. Blocking I/O.
pub fn ensure_cache_root(root: &Path) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|e| format!("could not create the agent cache folder {}: {e}", root.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(root, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("could not restrict the agent cache folder {}: {e}", root.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caches_point_inside_the_cache_root() {
        let root = cache_root(Path::new("/Users/o"));
        let root_s = root.to_str().unwrap().to_string();
        let env = agent_env(&root);
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        for (k, _) in CACHE_DIRS {
            assert!(get(k).unwrap().starts_with(&root_s), "{k} escapes the cache root");
        }
        assert_eq!(get("npm_config_cache"), Some(format!("{root_s}/npm").as_str()));
        assert_eq!(get("CARGO_HOME"), Some(format!("{root_s}/cargo").as_str()));
        assert_eq!(get("HISTFILE"), Some("/dev/null"));
        assert_eq!(get("NEXT_TELEMETRY_DISABLED"), Some("1"));
        assert_eq!(get("HOMEBREW_NO_AUTO_UPDATE"), Some("1"));
        for never in ["CARGO_TARGET_DIR", "RUSTUP_HOME", "XDG_CONFIG_HOME", "HOME", "PATH"] {
            assert_eq!(get(never), None, "{never} must not be redirected");
        }
        let mut names: Vec<&str> = env.iter().map(|(k, _)| k.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), env.len(), "no variable is set twice");
    }

    #[test]
    fn cache_root_lives_under_the_app_s_library_caches() {
        let id = crate::core::app_id::get();
        assert_eq!(cache_root(Path::new("/Users/o")), PathBuf::from(format!("/Users/o/Library/Caches/{id}/agent-cache")));
    }

    #[test]
    fn ensure_creates_the_root() {
        let dir = std::env::temp_dir().join(format!("dossier-agent-env-{}", std::process::id())).join("a/b");
        ensure_cache_root(&dir).unwrap();
        assert!(dir.is_dir());
        ensure_cache_root(&dir).unwrap();
        let _ = std::fs::remove_dir_all(dir.parent().unwrap().parent().unwrap());
    }
}
