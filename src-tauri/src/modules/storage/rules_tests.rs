use super::*;
use crate::modules::storage::model::WorktreeMeta;

const NOW: i64 = 1_800_000_000;

fn f(kind: &str, path: &str, newest_days_ago: i64) -> Finding {
    Finding {
        kind: kind.into(),
        path: path.into(),
        bytes: 2 << 30,
        files: 10,
        newest: Some(NOW - newest_days_ago * DAY),
        project_newest: None,
        worktree: None,
    }
}

fn ctx() -> Ctx {
    Ctx { now: NOW, ..Ctx::default() }
}

#[test]
fn ids_are_unique_and_kinds_exist() {
    let mut seen = HashSet::new();
    for r in RULES {
        assert!(seen.insert(r.id), "duplicate rule id {}", r.id);
        assert!(
            r.kind == crate::modules::storage::kinds::LARGE_FILE_KIND
                || crate::modules::storage::kinds::kind(r.kind).is_some(),
            "rule {} names an unknown kind {}",
            r.id,
            r.kind
        );
        assert!(r.why.ends_with('.') && r.when.ends_with('.'), "{} copy is full sentences", r.id);
    }
}

#[test]
fn actions_follow_the_command() {
    for r in RULES {
        match r.action() {
            Action::Trash => assert_eq!(r.cmd, Cmd::Trash, "{}", r.id),
            Action::Worktree => assert_eq!(r.cmd, Cmd::Worktree, "{}", r.id),
            Action::Delete => {
                assert_eq!(r.cmd, Cmd::Delete, "{}", r.id);
                assert_eq!(r.kind, crate::modules::storage::chrome_clones::KIND, "only Chrome's copies are deleted for good");
            }
            Action::Command => assert!(matches!(r.cmd, Cmd::Tool(_))),
            Action::Manual => assert!(!r.runnable && r.tier == Tier::Review, "{}", r.id),
        }
    }
    assert_eq!(find("npm_cache").map(|r| r.action()), Some(Action::Command));
    assert_eq!(find("xcode_derived").map(|r| r.action()), Some(Action::Trash));
    assert_eq!(find("ai_models").map(|r| r.action()), Some(Action::Trash), "per path; Ollama stays manual");
    assert_eq!(find("large_files").map(|r| r.action()), Some(Action::Manual));
    #[cfg(target_os = "macos")]
    assert_eq!(find("chrome_update_copies").map(|r| (r.action(), r.tier)), Some((Action::Delete, Tier::Safe)));
    #[cfg(not(target_os = "macos"))]
    assert!(find("chrome_update_copies").is_none(), "the kind is macOS only");
}

#[test]
fn idle_rules_use_the_project_time() {
    let c = ctx();
    let idle = find("rust_target_idle").unwrap();
    let active = find("rust_target_active").unwrap();
    let mut t = f("rust_target", "/h/dossier/src-tauri/target", 1);
    t.project_newest = Some(NOW - 20 * DAY);
    assert!((idle.qualifies)(&t, &c), "the project is idle even though target was just written");
    assert!(!(active.qualifies)(&t, &c));
    t.project_newest = Some(NOW - 2 * DAY);
    assert!(!(idle.qualifies)(&t, &c));
    assert!((active.qualifies)(&t, &c), "big target in an active project is a review item");
    t.bytes = 100 << 20;
    assert!(!(active.qualifies)(&t, &c), "small active targets are not worth a row");

    let nm = find("node_modules_idle").unwrap();
    assert!((nm.qualifies)(&f("node_modules", "/h/a/node_modules", 31), &c));
    assert!(!(nm.qualifies)(&f("node_modules", "/h/a/node_modules", 29), &c));
    let dl = find("old_downloads").unwrap();
    assert!((dl.qualifies)(&f("downloads", "/h/Downloads/x.dmg", 91), &c));
    assert!(!(dl.qualifies)(&f("downloads", "/h/Downloads/x.dmg", 10), &c));
}

#[test]
fn worktree_rules() {
    let meta = |branch: &str, merged: bool, dirty: bool| WorktreeMeta {
        repo: "/h/dossier".into(),
        branch: Some(branch.into()),
        merged,
        dirty,
    };
    let path = "/h/worktrees/dossier-x";
    let mut w = f("worktree", path, 3);
    w.worktree = Some(meta("dossier/x", true, false));
    let mut c = ctx();
    let safe = find("agent_worktrees").unwrap();
    let review = find("merged_worktrees").unwrap();
    assert!((safe.qualifies)(&w, &c));
    assert!(!(review.qualifies)(&w, &c));

    c.open_worktrees.insert(path.into());
    assert!(!(safe.qualifies)(&w, &c), "an open thread is never safe");
    assert!((review.qualifies)(&w, &c));

    c.live_worktrees.insert(path.into());
    assert!(!(safe.qualifies)(&w, &c) && !(review.qualifies)(&w, &c), "a live thread is never offered");

    let c = ctx();
    w.worktree = Some(meta("dossier/x", false, false));
    assert!(!(safe.qualifies)(&w, &c) && !(review.qualifies)(&w, &c), "unmerged is never offered");
    w.worktree = Some(meta("dossier/x", true, true));
    assert!(!(safe.qualifies)(&w, &c) && !(review.qualifies)(&w, &c), "dirty is never offered");
    w.worktree = Some(meta("feat/storage", true, false));
    assert!(!(safe.qualifies)(&w, &c) && (review.qualifies)(&w, &c), "owner worktrees are review only");
    w.worktree = None;
    assert!(!(safe.qualifies)(&w, &c) && !(review.qualifies)(&w, &c));
}

#[test]
fn missing_times_count_as_idle() {
    let mut x = f("node_modules", "/h/a/node_modules", 0);
    x.newest = None;
    assert!(idle_days(&x, NOW) > 10_000);
}
