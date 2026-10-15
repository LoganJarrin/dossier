use super::*;
use crate::modules::storage::model::{Action, Category, WorktreeMeta};
use crate::modules::storage::rules::find;

const HOME: &str = "/Users/o";

fn finding(path: &str) -> Finding {
    Finding {
        kind: "x".into(),
        path: path.into(),
        bytes: 1,
        files: 1,
        newest: None,
        project_newest: None,
        worktree: None,
    }
}

#[test]
fn quoting_and_paths() {
    assert_eq!(sq("it's"), r"'it'\''s'");
    assert_eq!(shell_path("/Users/o/Library/Developer/Xcode/DerivedData", HOME), "\"$HOME\"/'Library/Developer/Xcode/DerivedData'");
    assert_eq!(shell_path("/Volumes/x", HOME), "'/Volumes/x'");
    assert_eq!(shell_path("/Users/other/a", HOME), "'/Users/other/a'", "a sibling home is not under home");
    assert_eq!(trash_name("/Users/o/notes-app/node_modules", HOME), "notes-app__node_modules");
    assert_eq!(format_bytes(13_400_000_000), "13.4 GB");
    assert_eq!(format_bytes(52_000_000), "52 MB");
}

#[test]
fn trash_lines_are_moves_with_tool_overrides() {
    let rule = find("py_js_caches").unwrap();
    let a = finding("/Users/o/.cache/uv");
    let b = finding("/Users/o/.cache/pip's");
    let lines = lines_for(rule, &[&a, &b], HOME);
    assert_eq!(lines[0], "uv cache clean");
    assert_eq!(lines[1], "mv \"$HOME\"/'.cache/pip'\\''s' \"$TRASH\"/'.cache__pip'\\''s'");
    for l in &lines {
        assert!(!l.contains("rm "), "never rm");
    }
    let cmd = command_for(&lines, "2026-10-15 4.30 PM");
    assert!(cmd.starts_with("TRASH=\"$HOME/.Trash/Dossier cleanup 2026-10-15 4.30 PM\"\nmkdir -p \"$TRASH\"\n"));
}

#[test]
fn tool_and_worktree_lines() {
    let npm = find("npm_cache").unwrap();
    let a = finding("/Users/o/.npm/_cacache");
    assert_eq!(lines_for(npm, &[&a], HOME), vec!["npm cache clean --force".to_string()]);
    assert_eq!(command_for(&lines_for(npm, &[&a], HOME), "s"), "npm cache clean --force");

    let wt = find("agent_worktrees").unwrap();
    let mut w = finding("/Users/o/worktrees/dossier-x");
    w.worktree = Some(WorktreeMeta { repo: "/Users/o/dossier".into(), branch: None, merged: true, dirty: false });
    let bare = finding("/Users/o/worktrees/odd");
    let lines = lines_for(wt, &[&w, &bare], HOME);
    assert_eq!(lines[0], "git -C '/Users/o/dossier' worktree remove \"$HOME\"/'worktrees/dossier-x'");
    assert!(lines[1].starts_with('#'), "unknown worktrees are commented out");
}

#[test]
fn whole_script() {
    let rec = Recommendation {
        id: "xcode_derived".into(),
        tier: Tier::Safe,
        category: Category::BuildOutput,
        title: "Xcode DerivedData".into(),
        paths: vec!["/Users/o/Library/Developer/Xcode/DerivedData".into()],
        bytes: 6_400_000_000,
        partial: false,
        why: "These are Xcode's build products and indexes. Xcode rebuilds them on the next build.".into(),
        when: "Any time.".into(),
        command: String::new(),
        action: Action::Trash,
        manual_paths: Vec::new(),
        last_used: None,
    };
    let lines = vec!["mv \"$HOME\"/'Library/Developer/Xcode/DerivedData' \"$TRASH\"/'DerivedData'".to_string()];
    let s = build(&[ScriptItem { rec: &rec, lines }], "Oct 15, 2026 at 4:30 PM", "2026-10-15 4.30 PM");
    assert!(s.starts_with("#!/bin/bash\n# Dossier cleanup script, generated Oct 15, 2026 at 4:30 PM.\n"));
    assert!(s.contains("1 item totalling about 6.4 GB"));
    assert!(s.contains("# Xcode DerivedData · 6.4 GB · safe to remove"));
    assert_eq!(s.matches("TRASH=").count(), 1);
    assert!(s.lines().all(|l| l.len() <= 100));
}
