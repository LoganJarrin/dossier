//! The home-folder walk. Depth-first with an explicit stack (no recursion, no
//! parallel walker: one quiet background thread is kinder to an 8 GB laptop),
//! aggregating sizes as each folder closes so memory stays bounded.
//!
//! Sizes are allocated bytes (blocks × 512), symlinks are never followed,
//! hard-linked files count once, other volumes and iCloud placeholders are
//! skipped, and unreadable folders are counted rather than failing the scan.
//! Folders macOS guards with privacy prompts (`privacy`) are left out, not
//! even `stat`ed, unless the owner opted in.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::category::classify;
use super::fsmeta::{stat, Stat};
use super::kinds::{self, Kind, Matcher, LARGE_FILE, LARGE_FILE_KIND, MIN_CHILD_FINDING};
use super::model::{Category, Finding, Progress, ScanResult, TreeNode};
use super::privacy;
use super::tree::{Children, FILE_NODE_MIN, MAX_DEPTH};

/// Hard-link bookkeeping stops growing past this many inodes.
const MAX_LINKED: usize = 2_000_000;
/// Large-file candidates kept while walking (the best are listed later).
const MAX_LARGE: usize = 200;
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

struct Frame {
    path: PathBuf,
    rel: String,
    name: String,
    depth: usize,
    category: Category,
    markers: u8,
    kind: Option<&'static Kind>,
    /// Inside a finding other kinds may not nest in (including this one).
    opaque: bool,
    /// Left out of the owning project's "last changed" time.
    excluded: bool,
    pending: Vec<(PathBuf, String)>,
    bytes: u64,
    files: u64,
    newest: Option<i64>,
    newest_src: Option<i64>,
    children: Option<Children>,
    /// Build folders among the children, waiting for this project's time.
    waiting: Vec<Finding>,
}

struct Walk<'a, F: FnMut(&Progress)> {
    root_dev: u64,
    linked: HashSet<(u64, u64)>,
    findings: Vec<Finding>,
    large: Vec<Finding>,
    files: u64,
    dirs: u64,
    bytes: u64,
    unreadable: u64,
    include_private: bool,
    cancel: &'a AtomicBool,
    on_progress: F,
    last_progress: Instant,
}

/// Parent facts a child folder needs when it opens.
#[derive(Clone, Copy)]
struct ParentInfo {
    depth: usize,
    category: Category,
    markers: u8,
    opaque: bool,
}

fn join_rel(parent: &str, name: &str) -> String {
    if parent.is_empty() { name.to_string() } else { format!("{parent}/{name}") }
}

fn is_named(kind: Option<&Kind>) -> bool {
    matches!(kind.map(|k| k.matcher), Some(Matcher::Named { .. }))
}

impl<F: FnMut(&Progress)> Walk<'_, F> {
    /// Count a file once (hard links), returning its allocated bytes.
    fn count(&mut self, s: &Stat) -> u64 {
        if s.nlink > 1 {
            if self.linked.contains(&(s.dev, s.ino)) {
                return 0;
            }
            if self.linked.len() < MAX_LINKED {
                self.linked.insert((s.dev, s.ino));
            }
        }
        s.bytes
    }

    fn progress(&mut self, rel: &str) {
        if self.last_progress.elapsed() < PROGRESS_EVERY {
            return;
        }
        self.last_progress = Instant::now();
        let p = Progress { bytes: self.bytes, files: self.files, dirs: self.dirs, current: format!("~/{rel}") };
        (self.on_progress)(&p);
    }

    fn note_large(&mut self, f: Finding) {
        self.large.push(f);
        if self.large.len() > MAX_LARGE {
            self.large.sort_by(|a, b| b.bytes.cmp(&a.bytes));
            self.large.truncate(MAX_LARGE / 2);
        }
    }

    /// iCloud is never walked; private folders only when the owner opted in.
    fn walks_into(&self, rel: &str) -> bool {
        !kinds::is_skipped(rel) && (self.include_private || !privacy::is_private(rel))
    }

    /// Read one folder: count its files now, queue its sub-folders.
    fn open(&mut self, path: PathBuf, rel: String, name: String, own: Stat, parent: Option<ParentInfo>) -> Frame {
        self.dirs += 1;
        self.bytes += own.bytes;
        self.progress(&rel);
        let depth = parent.map(|p| p.depth + 1).unwrap_or(0);
        let parent_markers = parent.map(|p| p.markers).unwrap_or(0);
        let parent_opaque = parent.map(|p| p.opaque).unwrap_or(false);
        let kind = if depth == 0 { None } else { kinds::match_kind(&rel, &name, true, parent_markers, parent_opaque) };
        let opaque = parent_opaque || kind.is_some_and(|k| !k.nests);
        let mut frame = Frame {
            path: path.clone(),
            rel: rel.clone(),
            name: name.clone(),
            depth,
            category: Category::DevTools,
            markers: 0,
            kind,
            opaque,
            excluded: is_named(kind) || name == ".git",
            pending: Vec::new(),
            bytes: own.bytes,
            files: 0,
            newest: None,
            newest_src: None,
            children: (depth < MAX_DEPTH).then(|| Children::new(depth + 1)),
            waiting: Vec::new(),
        };
        let entries = match std::fs::read_dir(&path) {
            Ok(e) => e,
            Err(_) => {
                self.unreadable += 1;
                frame.category = parent.map(|p| p.category).unwrap_or(Category::DevTools);
                return frame;
            }
        };
        let mut file_nodes: Vec<TreeNode> = Vec::new();
        for entry in entries {
            let Ok(entry) = entry else {
                self.unreadable += 1;
                continue;
            };
            let child_name = entry.file_name().to_string_lossy().to_string();
            let Ok(ft) = entry.file_type() else {
                self.unreadable += 1;
                continue;
            };
            frame.markers |= kinds::marker_for(&child_name);
            if ft.is_symlink() {
                continue;
            }
            let child_rel = join_rel(&rel, &child_name);
            if ft.is_dir() {
                if self.walks_into(&child_rel) {
                    frame.pending.push((entry.path(), child_name));
                }
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                self.unreadable += 1;
                continue;
            };
            let s = stat(&meta);
            let bytes = self.count(&s);
            self.files += 1;
            self.bytes += bytes;
            frame.files += 1;
            frame.bytes += bytes;
            frame.newest = frame.newest.max(Some(s.mtime));
            frame.newest_src = frame.newest_src.max(Some(s.mtime));
            let child_path = entry.path().to_string_lossy().to_string();
            let as_finding = |kind: &str| Finding {
                kind: kind.to_string(),
                path: child_path.clone(),
                bytes,
                files: 1,
                newest: Some(s.mtime),
                project_newest: None,
                worktree: None,
            };
            if let Some(k) = kinds::match_kind(&child_rel, &child_name, false, frame.markers, opaque) {
                if bytes >= MIN_CHILD_FINDING {
                    self.findings.push(as_finding(k.id));
                }
            } else if bytes >= LARGE_FILE && !kinds::is_never_touch(&child_rel) {
                self.note_large(as_finding(LARGE_FILE_KIND));
            }
            if frame.children.is_some() && bytes >= FILE_NODE_MIN {
                file_nodes.push(TreeNode {
                    name: child_name,
                    path: child_path,
                    bytes,
                    files: 1,
                    category: Category::DevTools,
                    newest: Some(s.mtime),
                    is_dir: false,
                    other: false,
                    children: Vec::new(),
                });
            } else if let Some(c) = frame.children.as_mut() {
                c.add_other(bytes, 1, Some(s.mtime));
            }
        }
        let parent_cat = parent.map(|p| p.category).unwrap_or(Category::DevTools);
        frame.category =
            if depth == 0 { Category::DevTools } else { classify(&rel, &name, parent_cat, frame.markers, parent_markers) };
        if let Some(c) = frame.children.as_mut() {
            for mut n in file_nodes {
                n.category = frame.category;
                c.push(n);
            }
        }
        frame
    }

    /// Fold a finished folder into its parent (or return it as the root).
    fn close(&mut self, mut frame: Frame, parent: Option<&mut Frame>) -> Option<TreeNode> {
        for mut f in std::mem::take(&mut frame.waiting) {
            f.project_newest = frame.newest_src;
            self.findings.push(f);
        }
        let path = frame.path.to_string_lossy().to_string();
        if let Some(kind) = frame.kind {
            let finding = Finding {
                kind: kind.id.to_string(),
                path: path.clone(),
                bytes: frame.bytes,
                files: frame.files,
                newest: frame.newest,
                project_newest: None,
                worktree: None,
            };
            if is_named(Some(kind)) {
                // The project folder (the parent) adds its own time when it closes.
                frame.waiting.push(finding);
            } else if !matches!(kind.matcher, Matcher::ChildrenOf(_)) || frame.bytes >= MIN_CHILD_FINDING {
                self.findings.push(finding);
            }
        }
        let category = frame.category;
        let node = TreeNode {
            name: frame.name.clone(),
            path: path.clone(),
            bytes: frame.bytes,
            files: frame.files,
            category,
            newest: frame.newest,
            is_dir: true,
            other: false,
            children: frame.children.take().map(|c| c.finish(&path, category)).unwrap_or_default(),
        };
        let Some(p) = parent else {
            return Some(node);
        };
        p.bytes += frame.bytes;
        p.files += frame.files;
        p.newest = p.newest.max(frame.newest);
        if !frame.excluded {
            p.newest_src = p.newest_src.max(frame.newest_src);
        }
        p.waiting.append(&mut frame.waiting);
        match p.children.as_mut() {
            Some(c) if frame.depth <= MAX_DEPTH => c.push(node),
            Some(c) => c.add_other(node.bytes, node.files, node.newest),
            None => {}
        }
        None
    }
}

/// Walk `root` (the home folder). Returns `None` when cancelled.
pub fn scan(
    root: &Path,
    include_private: bool,
    cancel: &AtomicBool,
    on_progress: impl FnMut(&Progress),
) -> std::io::Result<Option<ScanResult>> {
    let meta = std::fs::symlink_metadata(root)?;
    let root_stat = stat(&meta);
    let mut walk = Walk {
        root_dev: root_stat.dev,
        linked: HashSet::new(),
        findings: Vec::new(),
        large: Vec::new(),
        files: 0,
        dirs: 0,
        bytes: 0,
        unreadable: 0,
        include_private,
        cancel,
        on_progress,
        last_progress: Instant::now(),
    };
    let first = walk.open(root.to_path_buf(), String::new(), "~".to_string(), root_stat, None);
    let mut stack = vec![first];
    loop {
        if walk.cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let Some(top) = stack.last_mut() else { break };
        if let Some((path, name)) = top.pending.pop() {
            let info = ParentInfo { depth: top.depth, category: top.category, markers: top.markers, opaque: top.opaque };
            let rel = join_rel(&top.rel, &name);
            match std::fs::symlink_metadata(&path) {
                Ok(m) if m.is_dir() => {
                    let s = stat(&m);
                    if s.dev == walk.root_dev {
                        let child = walk.open(path, rel, name, s, Some(info));
                        stack.push(child);
                    }
                }
                Ok(_) => {}
                Err(_) => walk.unreadable += 1,
            }
            continue;
        }
        let Some(done) = stack.pop() else { break };
        if let Some(root_node) = walk.close(done, stack.last_mut()) {
            let mut findings = walk.findings;
            findings.extend(walk.large);
            return Ok(Some(ScanResult { tree: root_node, findings, files: walk.files, unreadable: walk.unreadable }));
        }
    }
    Err(std::io::Error::other("the scan ended without reaching the home folder"))
}

#[cfg(test)]
#[path = "scan_tests.rs"]
mod tests;
