//! The size tree's bounded children (and edits to a cached tree). A folder
//! keeps its largest children only; the rest and its loose files become one
//! "Other" node, so memory stays bounded however many files a folder has.

use super::model::{Category, TreeNode};

/// Deepest level kept in the tree (home is 0).
pub const MAX_DEPTH: usize = 4;
/// Children kept per folder, by the children's depth.
const TOP_N: [usize; MAX_DEPTH + 1] = [0, 40, 20, 12, 8];
/// Smaller children go to "Other", by the children's depth.
const MIN_BYTES: [u64; MAX_DEPTH + 1] = [0, 1 << 20, 32 << 20, 64 << 20, 64 << 20];
/// Single files at least this big get their own tile.
pub const FILE_NODE_MIN: u64 = 256 << 20;

pub const OTHER: &str = "Other";

#[derive(Debug)]
pub struct Children {
    nodes: Vec<TreeNode>,
    limit: usize,
    min: u64,
    other_bytes: u64,
    other_files: u64,
    other_newest: Option<i64>,
}

impl Children {
    pub fn new(child_depth: usize) -> Self {
        let d = child_depth.min(MAX_DEPTH);
        Self { nodes: Vec::new(), limit: TOP_N[d], min: MIN_BYTES[d], other_bytes: 0, other_files: 0, other_newest: None }
    }

    /// Small leftovers (loose files, pruned children) go to "Other".
    pub fn add_other(&mut self, bytes: u64, files: u64, newest: Option<i64>) {
        self.other_bytes += bytes;
        self.other_files += files;
        self.other_newest = self.other_newest.max(newest);
    }

    pub fn push(&mut self, node: TreeNode) {
        if node.bytes < self.min {
            self.add_other(node.bytes, node.files, node.newest);
            return;
        }
        self.nodes.push(node);
        if self.nodes.len() > self.limit * 3 {
            self.compact();
        }
    }

    fn compact(&mut self) {
        self.nodes.sort_by(|a, b| b.bytes.cmp(&a.bytes));
        if self.nodes.len() > self.limit {
            let tail: Vec<TreeNode> = self.nodes.drain(self.limit..).collect();
            for n in tail {
                self.add_other(n.bytes, n.files, n.newest);
            }
        }
    }

    /// The kept children, largest first, plus an "Other" node when needed.
    pub fn finish(mut self, parent_path: &str, category: Category) -> Vec<TreeNode> {
        self.compact();
        if self.other_bytes > 0 {
            self.nodes.push(TreeNode {
                name: OTHER.to_string(),
                path: parent_path.to_string(),
                bytes: self.other_bytes,
                files: self.other_files,
                category,
                newest: self.other_newest,
                is_dir: false,
                other: true,
                children: Vec::new(),
            });
        }
        self.nodes
    }
}

fn is_within(path: &str, root: &str) -> bool {
    path == root || (path.len() > root.len() && path.starts_with(root) && path.as_bytes()[root.len()] == b'/')
}

/// A copy of `node` with `bytes`/`files` taken off every node on the way to
/// `path`, and the node at `path` itself dropped. Used after a cleanup so the
/// cached treemap reflects what was removed without a rescan.
pub fn without(node: &TreeNode, path: &str, bytes: u64, files: u64) -> TreeNode {
    if !is_within(path, &node.path) || node.other {
        return node.clone();
    }
    let children = node
        .children
        .iter()
        .filter(|c| c.other || c.path != path)
        .map(|c| if !c.other && is_within(path, &c.path) { without(c, path, bytes, files) } else { c.clone() })
        .collect();
    TreeNode {
        bytes: node.bytes.saturating_sub(bytes),
        files: node.files.saturating_sub(files),
        children,
        ..node.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(name: &str, path: &str, bytes: u64) -> TreeNode {
        TreeNode {
            name: name.into(),
            path: path.into(),
            bytes,
            files: 1,
            category: Category::Code,
            newest: Some(1),
            is_dir: true,
            other: false,
            children: Vec::new(),
        }
    }

    #[test]
    fn keeps_the_largest_and_merges_the_rest() {
        let mut c = Children::new(MAX_DEPTH);
        for i in 0..40u64 {
            c.push(n(&format!("d{i}"), &format!("/h/d{i}"), (100 + i) << 20));
        }
        c.add_other(5, 2, Some(9));
        let out = c.finish("/h", Category::DevTools);
        assert_eq!(out.len(), TOP_N[MAX_DEPTH] + 1);
        assert_eq!(out[0].name, "d39", "largest first");
        let other = out.last().unwrap();
        assert!(other.other && other.name == OTHER);
        let kept: u64 = out.iter().map(|x| x.bytes).sum();
        let all: u64 = (0..40u64).map(|i| (100 + i) << 20).sum::<u64>() + 5;
        assert_eq!(kept, all, "nothing is lost when merging");
        assert_eq!(other.newest, Some(9));
    }

    #[test]
    fn tiny_children_go_straight_to_other() {
        let mut c = Children::new(2);
        c.push(n("small", "/h/a/small", 1024));
        let out = c.finish("/h/a", Category::Code);
        assert_eq!(out.len(), 1);
        assert!(out[0].other);
    }

    #[test]
    fn without_drops_the_node_and_shrinks_ancestors() {
        let mut leaf_parent = n("p", "/h/p", 300);
        leaf_parent.children = vec![n("nm", "/h/p/nm", 200), n("src", "/h/p/src", 100)];
        let mut root = n("~", "/h", 1000);
        root.children = vec![leaf_parent, n("q", "/h/q", 700)];
        let t = without(&root, "/h/p/nm", 200, 1);
        assert_eq!(t.bytes, 800);
        assert_eq!(t.children[0].bytes, 100);
        assert_eq!(t.children[0].children.len(), 1);
        assert_eq!(t.children[1].bytes, 700, "siblings are untouched");
        // A path deeper than the tree shrinks the deepest ancestor kept.
        let t2 = without(&root, "/h/q/a/b/c", 50, 0);
        assert_eq!(t2.children[1].bytes, 650);
        assert_eq!(without(&root, "/elsewhere", 5, 0), root);
    }
}
