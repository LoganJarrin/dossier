use super::*;
use crate::modules::storage::model::{Action, WorktreeMeta};
use crate::modules::storage::rules::DAY;

const HOME: &str = "/Users/o";
const NOW: i64 = 1_800_000_000;
const GB: u64 = 1_000_000_000;

fn f(kind: &str, path: &str, bytes: u64, days_ago: i64) -> Finding {
    Finding {
        kind: kind.into(),
        path: path.into(),
        bytes,
        files: 1,
        newest: Some(NOW - days_ago * DAY),
        project_newest: None,
        worktree: None,
    }
}

fn ctx() -> Ctx {
    Ctx { now: NOW, ..Ctx::default() }
}

fn ids(b: &[Built]) -> Vec<String> {
    b.iter().map(|x| x.rec.id.clone()).collect()
}

#[test]
fn safe_first_then_by_size_and_small_items_dropped() {
    let fs = vec![
        f("npm_cache", "/Users/o/.npm/_cacache", 13 * GB, 1),
        f("xcode_derived", "/Users/o/Library/Developer/Xcode/DerivedData", 6 * GB, 1),
        f("ai_models", "/Users/o/.ollama/models", 16 * GB, 1),
        f("gradle_caches", "/Users/o/.gradle/caches", 10_000_000, 1),
    ];
    let out = build(&fs, &ctx(), HOME, "s");
    assert_eq!(ids(&out), vec!["npm_cache", "xcode_derived", "ai_models"]);
    assert_eq!(out[0].rec.action, Action::Command);
    assert_eq!(out[2].rec.tier, Tier::Review);
    assert_eq!(out[2].rec.action, Action::Manual, "Ollama alone is cleaned up by hand");
    assert_eq!(out[2].rec.manual_paths, vec!["/Users/o/.ollama/models".to_string()]);
}

#[test]
fn mixed_items_skip_only_their_manual_paths() {
    let fs = vec![
        f("ai_models", "/Users/o/.ollama/models", 16 * GB, 1),
        f("ai_models", "/Users/o/.cache/huggingface/hub", 4 * GB, 1),
    ];
    let out = build(&fs, &ctx(), HOME, "s");
    assert_eq!(out[0].rec.action, Action::Trash);
    assert_eq!(out[0].rec.manual_paths, vec!["/Users/o/.ollama/models".to_string()]);
    assert_eq!(out[0].rec.paths.len(), 2);
}

#[test]
fn keeps_the_newest_two_per_folder() {
    let ds = "/Users/o/Library/Developer/Xcode/iOS DeviceSupport";
    let ws = "/Users/o/Library/Developer/Xcode/watchOS DeviceSupport";
    let fs = vec![
        f("device_support", &format!("{ds}/16.0"), GB, 400),
        f("device_support", &format!("{ds}/17.0"), GB, 200),
        f("device_support", &format!("{ds}/18.0"), GB, 10),
        f("device_support", &format!("{ds}/26.0"), GB, 1),
        f("device_support", &format!("{ws}/10.0"), GB, 300),
    ];
    let out = build(&fs, &ctx(), HOME, "s");
    let r = &out[0].rec;
    assert_eq!(r.id, "device_support");
    assert_eq!(r.paths.len(), 2, "two old iOS versions; watchOS has only one");
    assert!(r.paths.iter().all(|p| p.ends_with("16.0") || p.ends_with("17.0")));
    assert_eq!(r.last_used, Some(NOW - 200 * DAY));
}

#[test]
fn inner_paths_go_to_the_outer_item() {
    let wt = "/Users/o/worktrees/dossier-x";
    let mut w = f("worktree", wt, 8 * GB, 40);
    w.worktree = Some(WorktreeMeta { repo: "/Users/o/dossier".into(), branch: Some("dossier/x".into()), merged: true, dirty: false });
    let mut target = f("rust_target", &format!("{wt}/src-tauri/target"), 6 * GB, 40);
    target.project_newest = Some(NOW - 40 * DAY);
    let mut other_target = f("rust_target", "/Users/o/drone-tracker/target", 3 * GB, 40);
    other_target.project_newest = Some(NOW - 40 * DAY);
    let fs = vec![w, target, other_target];
    let out = build(&fs, &ctx(), HOME, "s");
    let rt = out.iter().find(|b| b.rec.id == "rust_target_idle").unwrap();
    assert_eq!(rt.rec.paths, vec!["/Users/o/drone-tracker/target".to_string()]);
    assert_eq!(rt.rec.bytes, 3 * GB);
    assert!(out.iter().any(|b| b.rec.id == "agent_worktrees"));
}

#[test]
fn large_files_skip_covered_and_never_touch_paths() {
    let fs = vec![
        f("ai_models", "/Users/o/.ollama/models", 9 * GB, 1),
        f("large_file", "/Users/o/.ollama/models/blobs/sha256-a", 5 * GB, 1),
        f("large_file", "/Users/o/vm/disk.img", 4 * GB, 1),
        f("large_file", "/Users/o/Documents/thesis.mov", 4 * GB, 1),
    ];
    let out = build(&fs, &ctx(), HOME, "s");
    let lf = out.iter().find(|b| b.rec.id == "large_files").unwrap();
    assert_eq!(lf.rec.paths, vec!["/Users/o/vm/disk.img".to_string()]);
}

#[test]
fn commands_are_attached() {
    let fs = vec![f("xcode_derived", "/Users/o/Library/Developer/Xcode/DerivedData", 6 * GB, 1)];
    let out = build(&fs, &ctx(), HOME, "2026-10-15");
    assert!(out[0].rec.command.contains("mv \"$HOME\"/'Library/Developer/Xcode/DerivedData'"));
    assert_eq!(out[0].lines.len(), 1);
    assert!(is_inside("/a/b", "/a") && !is_inside("/ab", "/a") && !is_inside("/a", "/a"));
}
