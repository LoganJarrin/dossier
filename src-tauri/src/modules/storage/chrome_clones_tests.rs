use super::*;
use chrono::TimeZone;

const BASE: &str = "/private/var/folders/ab/xyz123/X/com.google.Chrome.code_sign_clone";

fn copy(name: &str, mtime: i64) -> Leftover {
    Leftover { path: Path::new(BASE).join(name), mtime, bytes: 1 << 30, files: 10 }
}

fn names(v: &[Leftover]) -> Vec<String> {
    v.iter().map(|l| l.path.file_name().unwrap().to_string_lossy().into_owned()).collect()
}

#[test]
fn keeps_the_newest_and_offers_the_rest_oldest_first() {
    let v = vec![copy("code_sign_clone.b", 200), copy("code_sign_clone.c", 300), copy("code_sign_clone.a", 100)];
    assert_eq!(names(&pick_deletable(&v)), ["code_sign_clone.a", "code_sign_clone.b"]);
}

#[test]
fn nothing_to_delete_when_empty_or_only_one() {
    assert!(pick_deletable(&[]).is_empty());
    assert!(pick_deletable(&[copy("code_sign_clone.a", 100)]).is_empty());
}

#[test]
fn copies_tied_for_newest_are_all_kept() {
    let v = vec![copy("code_sign_clone.a", 300), copy("code_sign_clone.b", 300), copy("code_sign_clone.c", 100)];
    assert_eq!(names(&pick_deletable(&v)), ["code_sign_clone.c"]);
    let all_tied = vec![copy("code_sign_clone.a", 300), copy("code_sign_clone.b", 300)];
    assert!(pick_deletable(&all_tied).is_empty());
}

#[test]
fn only_direct_clone_children_validate() {
    fn ok(p: &str) -> bool {
        validate(Path::new(p), Path::new(BASE)).is_ok()
    }
    assert!(ok(&format!("{BASE}/code_sign_clone.Ab12_x")));
    assert!(!ok(BASE), "the folder itself");
    assert!(!ok(&format!("{BASE}/code_sign_clone.")), "no suffix");
    assert!(!ok(&format!("{BASE}/code_sign_clone..")));
    assert!(!ok(&format!("{BASE}/other")));
    assert!(!ok(&format!("{BASE}/code_sign_clone.a/inner")), "a grandchild");
    assert!(!ok(&format!("{BASE}/../code_sign_clone.a")));
    assert!(!ok(&format!("{BASE}/./code_sign_clone.a")));
    assert!(!ok("/private/var/folders/ab/xyz123/X/code_sign_clone.a"), "a sibling folder");
    assert!(!ok("code_sign_clone.a"), "relative");
    let wrong_base = Path::new("/Users/o/com.google.Chrome.code_sign_clone");
    assert!(validate(&wrong_base.join("code_sign_clone.a"), wrong_base).is_err(), "base must sit in X");
    assert!(!is_base(Path::new("/private/var/folders/ab/xyz123/X/other")));
}

#[test]
fn folder_comes_from_darwin_user_dir() {
    assert_eq!(
        folder_for(Path::new("/var/folders/ab/xyz123/0/")),
        Some(PathBuf::from("/var/folders/ab/xyz123/X/com.google.Chrome.code_sign_clone"))
    );
    assert_eq!(folder_for(Path::new("/var/folders/ab/xyz123/T/")), None);
    assert_eq!(folder_for(Path::new("relative/0")), None);
}

#[test]
fn due_every_thirty_days() {
    let now = Utc.with_ymd_and_hms(2026, 12, 12, 9, 0, 0).unwrap();
    assert!(due(None, now), "never run");
    assert!(!due(Some(now - chrono::Duration::days(29)), now));
    assert!(due(Some(now - chrono::Duration::days(30)), now));
    assert!(!due(Some(now), now), "just ran");
    assert!(due(Some(now + chrono::Duration::days(5)), now), "a last run in the future");
}

#[test]
fn script_lines_use_getconf_and_refuse_odd_names() {
    let line = script_line(&format!("{BASE}/code_sign_clone.abc"));
    assert_eq!(line, "rm -rf -- \"$(getconf DARWIN_USER_DIR)\"/../X/com.google.Chrome.code_sign_clone/'code_sign_clone.abc'");
    assert!(script_line("/Users/o/Documents").starts_with('#'));
}

#[cfg(unix)]
#[test]
fn delete_keeps_the_newest_and_never_follows_links() {
    let root = std::env::temp_dir().join(format!("dossier-chrome-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let base = root.join("X").join(FOLDER);
    std::fs::create_dir_all(&base).unwrap();
    let base = std::fs::canonicalize(&base).unwrap();
    let outside = root.join("keep-me");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("file"), "x").unwrap();
    let set_mtime = |p: &Path, secs: i64| {
        let c = std::ffi::CString::new(p.to_str().unwrap()).unwrap();
        let t = libc::timeval { tv_sec: secs as libc::time_t, tv_usec: 0 };
        // SAFETY: `c` is a valid path and `t` two valid timevals.
        assert_eq!(unsafe { libc::utimes(c.as_ptr(), [t, t].as_ptr()) }, 0);
    };
    for (name, t) in [("code_sign_clone.old", 1_000), ("code_sign_clone.mid", 2_000), ("code_sign_clone.new", 3_000)] {
        let p = base.join(name);
        std::fs::create_dir_all(p.join("Google Chrome.app")).unwrap();
        std::os::unix::fs::symlink(&outside, p.join("Google Chrome.app/link")).unwrap();
        set_mtime(&p, t);
    }
    std::os::unix::fs::symlink(&outside, base.join("code_sign_clone.link")).unwrap();
    std::fs::create_dir_all(base.join("unrelated")).unwrap();

    let done = delete_old(&base);
    assert!(done.errors.is_empty(), "{:?}", done.errors);
    assert_eq!(names(&done.removed), ["code_sign_clone.old", "code_sign_clone.mid"]);
    assert!(base.join("code_sign_clone.new").is_dir(), "the newest stays");
    assert!(base.join("unrelated").is_dir(), "other names stay");
    assert!(std::fs::symlink_metadata(base.join("code_sign_clone.link")).is_ok(), "links are never deleted");
    assert!(outside.join("file").is_file(), "nothing behind a link is touched");
    assert!(delete_old(&base).removed.is_empty(), "only one copy left");
    assert!(!delete_old(&root.join("X")).errors.is_empty(), "refuses a folder that is not Chrome's");
    let _ = std::fs::remove_dir_all(&root);
}
