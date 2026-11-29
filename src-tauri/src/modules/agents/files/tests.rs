use std::path::{Path, PathBuf};
use std::process::Command;

use super::list::{build, EntryKind, FileEntry};
use super::paths::{check_relative, resolve};
use super::read::{self, decode, FileBody, MAX_TEXT};

/// A scratch folder holding `wt/` (the worktree) and `outside/`; removed on drop.
struct Scratch {
    base: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Scratch {
        let base = std::env::temp_dir().join(format!("dossier-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("wt/src")).unwrap();
        std::fs::create_dir_all(base.join("outside")).unwrap();
        std::fs::write(base.join("outside/secret.txt"), "top secret").unwrap();
        std::fs::write(base.join("wt/src/main.rs"), "fn main() {}\n").unwrap();
        // temp_dir is under /var on macOS, which is a symlink to /private/var.
        Scratch { base: base.canonicalize().unwrap() }
    }

    fn wt(&self) -> PathBuf {
        self.base.join("wt")
    }

    fn write(&self, rel: &str, bytes: &[u8]) {
        let p = self.wt().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn symlink(target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

#[test]
fn lexical_check_refuses_escapes() {
    for bad in ["", "/etc/passwd", "../outside/secret.txt", "src/../../outside/secret.txt", "./src/main.rs", "src/..", "a\0b"] {
        assert!(check_relative(bad).is_err(), "{bad:?} should be refused");
    }
    assert!(check_relative(&"a/".repeat(3000)).is_err(), "overlong paths are refused");
    assert!(check_relative("src/main.rs").is_ok());
    assert!(check_relative(".github/workflows/ci.yml").is_ok(), "dotfiles are fine");
}

#[test]
fn resolve_stays_inside_the_worktree() {
    let s = Scratch::new("resolve");
    let wt = s.wt();
    assert_eq!(resolve(&wt, "src/main.rs").unwrap(), wt.join("src/main.rs"));
    let abs = s.base.join("outside/secret.txt");
    assert!(resolve(&wt, abs.to_str().unwrap()).is_err(), "absolute paths are refused");
    assert!(resolve(&wt, "../outside/secret.txt").is_err());
    assert!(resolve(&wt, "src/missing.rs").is_err());

    symlink(&s.base.join("outside/secret.txt"), &wt.join("leak.txt"));
    assert!(resolve(&wt, "leak.txt").is_err(), "a file symlink out of the worktree is refused");
    symlink(&s.base.join("outside"), &wt.join("outdir"));
    assert!(resolve(&wt, "outdir/secret.txt").is_err(), "so is a path through a directory symlink out");
    symlink(Path::new("src/main.rs"), &wt.join("inside.rs"));
    assert_eq!(resolve(&wt, "inside.rs").unwrap(), wt.join("src/main.rs"), "a symlink within the worktree is followed");
    assert!(read::read(&wt, "leak.txt").is_err(), "reading goes through the same gate");
}

#[test]
fn binary_detection() {
    assert_eq!(decode(b"hello\n".to_vec(), false).as_deref(), Some("hello\n"));
    assert_eq!(decode(Vec::new(), false).as_deref(), Some(""));
    assert!(decode(b"PNG\0\x01\x02".to_vec(), false).is_none(), "a NUL byte means binary");
    assert!(decode(vec![b'a', 0xFF, 0xFE, b'b'], false).is_none(), "invalid UTF-8 is binary");
    let mut cut = "café".as_bytes().to_vec();
    cut.pop();
    assert!(decode(cut.clone(), false).is_none(), "a cut character in a whole file is invalid");
    assert_eq!(decode(cut, true).as_deref(), Some("caf"), "but fine where the read stopped");
    let mut late = vec![b'a'; 9000];
    late.push(0);
    assert!(decode(late, false).is_some(), "only the first 8000 bytes are sniffed for NUL");
}

#[test]
fn reading_text_images_binary_and_large_files() {
    let s = Scratch::new("read");
    let wt = s.wt();
    match read::read(&wt, "src/main.rs").unwrap().body {
        FileBody::Text { text, truncated } => {
            assert_eq!(text, "fn main() {}\n");
            assert!(!truncated);
        }
        other => panic!("expected text, got {other:?}"),
    }
    s.write("big.log", &vec![b'x'; MAX_TEXT + 10]);
    let v = read::read(&wt, "big.log").unwrap();
    assert_eq!(v.size, (MAX_TEXT + 10) as u64);
    match v.body {
        FileBody::Text { text, truncated } => {
            assert!(truncated);
            assert_eq!(text.len(), MAX_TEXT);
        }
        other => panic!("expected truncated text, got {other:?}"),
    }
    s.write("blob.bin", &[0, 1, 2, 3]);
    assert_eq!(read::read(&wt, "blob.bin").unwrap().body, FileBody::Binary);
    s.write("img/dot.PNG", &[0x89, b'P', b'N', b'G']);
    assert_eq!(read::read(&wt, "img/dot.PNG").unwrap().body, FileBody::Image { mime: "image/png".into(), data: "iVBORw==".into() });
    assert!(read::read(&wt, "src").is_err(), "a directory is not a file");
}

#[test]
fn build_dedupes_and_adds_directories() {
    let raw = "README.md\0src/a/b.rs\0src/a/b.rs\0src/c.rs\0gone.rs\0vendor/lib/\0";
    let tree = build(raw, 100, |p| if p == "gone.rs" { None } else { Some(EntryKind::File) });
    let got: Vec<(&str, EntryKind)> = tree.entries.iter().map(|e| (e.path.as_str(), e.kind)).collect();
    assert_eq!(
        got,
        vec![
            ("README.md", EntryKind::File),
            ("src", EntryKind::Dir),
            ("src/a", EntryKind::Dir),
            ("src/a/b.rs", EntryKind::File),
            ("src/c.rs", EntryKind::File),
            ("vendor", EntryKind::Dir),
            ("vendor/lib", EntryKind::Dir),
        ]
    );
    assert!(!tree.truncated);
    let capped = build(raw, 3, |_| Some(EntryKind::File));
    assert_eq!(capped.entries.len(), 3);
    assert!(capped.truncated);
    assert_eq!(capped.entries[2], FileEntry { path: "src/a".into(), kind: EntryKind::Dir });
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git").args(args).current_dir(dir).env("GIT_OPTIONAL_LOCKS", "0").output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

#[tokio::test]
async fn listing_respects_gitignore() {
    let s = Scratch::new("list");
    let wt = s.wt();
    git(&wt, &["init", "-q"]);
    s.write(".gitignore", b"*.log\nbuild/\n");
    s.write("tracked_then_deleted.txt", b"x");
    s.write("notes.md", b"untracked but not ignored");
    s.write("debug.log", b"ignored");
    s.write("build/out.js", b"ignored dir");
    git(&wt, &["add", ".gitignore", "src/main.rs", "tracked_then_deleted.txt"]);
    std::fs::remove_file(wt.join("tracked_then_deleted.txt")).unwrap();
    symlink(&s.base.join("outside"), &wt.join("outdir"));

    let tree = super::list::list(&wt).await.unwrap();
    let paths: Vec<&str> = tree.entries.iter().map(|e| e.path.as_str()).collect();
    assert!(paths.contains(&".gitignore"));
    assert!(paths.contains(&"src") && paths.contains(&"src/main.rs"));
    assert!(paths.contains(&"notes.md"), "untracked files that are not ignored are listed");
    assert!(!paths.iter().any(|p| p.ends_with(".log") || p.starts_with("build")), "ignored files are not: {paths:?}");
    assert!(!paths.contains(&"tracked_then_deleted.txt"), "a file deleted from the worktree is not listed");
    let link = tree.entries.iter().find(|e| e.path == "outdir").expect("the symlink itself is listed");
    assert_eq!(link.kind, EntryKind::Symlink, "and never walked into");
    assert!(!paths.iter().any(|p| p.starts_with("outdir/")));
}
