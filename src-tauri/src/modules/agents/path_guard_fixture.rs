//! Test fixture for the path guard: a fake home folder in the temp dir with
//! a worktree, the original checkout, a dotfile and two symlinks, laid out
//! like the real thing (`~/worktrees/<repo>-<slug>` next to `~/<repo>`).

use std::path::{Path, PathBuf};

use super::path_guard::{Roots, Verdict};

pub struct Fx {
    pub home: PathBuf,
    pub wt: PathBuf,
    pub origin: PathBuf,
    pub roots: Roots,
}

impl Fx {
    pub fn new(name: &str) -> Fx {
        let base = std::env::temp_dir().join(format!("dossier-pg-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let home = base.join("home");
        let wt = home.join("worktrees/repo-a");
        let origin = home.join("repo");
        for d in [wt.join("src"), wt.join(".claude"), origin.join("src")] {
            std::fs::create_dir_all(&d).expect("fixture dir");
        }
        std::fs::write(wt.join("src/a.rs"), "fn main() {}").expect("fixture file");
        std::fs::write(origin.join("README.md"), "readme").expect("fixture file");
        std::fs::write(home.join(".zshrc"), "secret").expect("fixture file");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&home, wt.join("escape")).expect("symlink");
            std::os::unix::fs::symlink(wt.join("src"), wt.join("inner")).expect("symlink");
        }
        let roots = Roots::new(&wt, &origin, &home);
        let (home, wt, origin) = (roots.home.clone(), roots.worktree.clone(), roots.origin.clone());
        Fx { home, wt, origin, roots }
    }

    pub fn wt_str(&self) -> String {
        self.wt.to_string_lossy().to_string()
    }

    pub fn origin_str(&self) -> String {
        self.origin.to_string_lossy().to_string()
    }

    pub fn cwd(&self) -> &Path {
        &self.wt
    }
}

impl Drop for Fx {
    fn drop(&mut self) {
        if let Some(base) = self.home.parent() {
            let _ = std::fs::remove_dir_all(base);
        }
    }
}

/// The denial reason, or "allow".
pub fn reason(v: &Verdict) -> String {
    match v {
        Verdict::Allow => "allow".into(),
        Verdict::Deny(d) => d.reason.clone(),
    }
}

pub fn target(v: &Verdict) -> String {
    match v {
        Verdict::Allow => String::new(),
        Verdict::Deny(d) => d.target.clone(),
    }
}
