use std::fs;
use std::sync::atomic::AtomicBool;

use super::*;

fn tmp(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("dossier-storage-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

fn write(p: &Path, bytes: usize) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, vec![7u8; bytes]).unwrap();
}

#[test]
fn sizes_findings_and_symlinks() {
    let home = tmp("walk");
    write(&home.join("proj/package.json"), 10);
    write(&home.join("proj/src/index.ts"), 5000);
    write(&home.join("proj/node_modules/a/package.json"), 10);
    write(&home.join("proj/node_modules/a/dist/x.js"), 20_000);
    write(&home.join(".npm/_cacache/blob"), 30_000);
    write(&home.join("Documents/proj/package.json"), 10);
    write(&home.join("Documents/proj/node_modules/x"), 10_000);
    write(&home.join("Library/Mobile Documents/icloud.bin"), 50_000);
    #[cfg(unix)]
    std::os::unix::fs::symlink(home.join(".npm"), home.join("npm-link")).unwrap();
    #[cfg(unix)]
    fs::hard_link(home.join("proj/src/index.ts"), home.join("proj/src/index-copy.ts")).unwrap();

    let cancel = AtomicBool::new(false);
    let mut ticks = 0;
    let res = scan(&home, true, &cancel, |_| ticks += 1).unwrap().unwrap();
    let kinds: Vec<(&str, &str)> = res
        .findings
        .iter()
        .map(|f| (f.kind.as_str(), f.path.strip_prefix(home.to_str().unwrap()).unwrap()))
        .collect();
    assert!(kinds.contains(&("npm_cache", "/.npm/_cacache")));
    assert!(kinds.contains(&("node_modules", "/proj/node_modules")));
    assert!(!kinds.iter().any(|(k, _)| *k == "js_build"), "dist inside node_modules is not a finding");
    assert!(!kinds.iter().any(|(_, p)| p.starts_with("/Documents")), "never-touch folders yield nothing");

    let nm = res.findings.iter().find(|f| f.kind == "node_modules").unwrap();
    assert!(nm.project_newest.is_some(), "the project's own time is filled in");
    assert!(nm.bytes >= 20_000);

    // iCloud is skipped and the symlink is not followed: home is roughly the
    // real files once each (allocation rounds up to blocks).
    let real = 10 + 5000 + 10 + 20_000 + 30_000 + 10 + 10_000;
    assert!(res.tree.bytes >= real as u64);
    assert!(res.tree.bytes < real as u64 + 200_000, "no iCloud, no symlink target, hard link once: {}", res.tree.bytes);
    assert!(!res.tree.children.iter().any(|c| c.name == "npm-link"));
    assert_eq!(res.tree.children[0].bytes, res.tree.children.iter().map(|c| c.bytes).max().unwrap(), "largest first");
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn cancel_returns_none() {
    let home = tmp("cancel");
    write(&home.join("a/b"), 10);
    let cancel = AtomicBool::new(true);
    assert!(scan(&home, true, &cancel, |_| {}).unwrap().is_none());
    let _ = fs::remove_dir_all(&home);
}

#[cfg(unix)]
#[test]
fn unreadable_folders_are_counted() {
    use std::os::unix::fs::PermissionsExt;
    let home = tmp("perm");
    write(&home.join("locked/secret"), 10);
    fs::set_permissions(home.join("locked"), fs::Permissions::from_mode(0o000)).unwrap();
    let locked = fs::read_dir(home.join("locked")).is_err();
    let cancel = AtomicBool::new(false);
    let res = scan(&home, true, &cancel, |_| {}).unwrap().unwrap();
    fs::set_permissions(home.join("locked"), fs::Permissions::from_mode(0o755)).unwrap();
    // Root can read anything; only assert when the lock took effect.
    if locked {
        assert!(res.unreadable >= 1, "the locked folder is counted, not fatal");
    }
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn private_folders_are_not_walked_unless_opted_in() {
    let home = tmp("private");
    write(&home.join("Desktop/a.bin"), 40_000);
    write(&home.join("Downloads/old.dmg"), 2_100_000);
    write(&home.join("Library/Containers/com.apple.Notes/Data/x"), 40_000);
    write(&home.join("Library/Caches/Homebrew/b"), 4_000);
    let cancel = AtomicBool::new(false);
    let res = scan(&home, false, &cancel, |_| {}).unwrap().unwrap();
    assert!(res.tree.bytes < 1_000_000, "private bytes are left out: {}", res.tree.bytes);
    assert!(!res.findings.iter().any(|f| f.kind == "downloads"), "Downloads is not walked");
    assert!(!res.tree.children.iter().any(|c| c.name == "Desktop"));
    assert!(res.findings.iter().any(|f| f.kind == "homebrew_cache"), "caches are still found");
    let all = scan(&home, true, &cancel, |_| {}).unwrap().unwrap();
    assert!(all.tree.bytes >= 2_180_000, "opted in, everything counts");
    assert!(all.findings.iter().any(|f| f.kind == "downloads"));
    let _ = fs::remove_dir_all(&home);
}
