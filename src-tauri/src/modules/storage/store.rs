//! The cached scan in `storage_scans`: the newest row is what the page shows
//! on open. Only a few rows are kept.

use rusqlite::{Connection, OptionalExtension};

use super::model::{Finding, ScanInfo, ScanResult, TreeNode};
use crate::core::error::AppResult;

const KEEP: i64 = 3;

/// A cached scan, parsed.
#[derive(Debug, Clone, PartialEq)]
pub struct Cached {
    pub id: i64,
    pub info: ScanInfo,
    pub tree: TreeNode,
    pub findings: Vec<Finding>,
}

/// A scan encoded for its row. Built with `encode` before taking the
/// database lock: the tree JSON can run to megabytes.
pub struct Encoded {
    root: String,
    bytes: i64,
    files: i64,
    unreadable: i64,
    tree_json: String,
    findings_json: String,
}

pub fn encode(r: &ScanResult) -> AppResult<Encoded> {
    Ok(Encoded {
        root: r.tree.path.clone(),
        bytes: r.tree.bytes as i64,
        files: r.files as i64,
        unreadable: r.unreadable as i64,
        tree_json: serde_json::to_string(&r.tree)?,
        findings_json: serde_json::to_string(&r.findings)?,
    })
}

pub fn save(c: &Connection, started_at: &str, finished_at: &str, e: &Encoded) -> AppResult<i64> {
    c.execute(
        "INSERT INTO storage_scans (started_at, finished_at, root, scanned_bytes, files, unreadable, tree_json, findings_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        rusqlite::params![started_at, finished_at, e.root, e.bytes, e.files, e.unreadable, e.tree_json, e.findings_json],
    )?;
    let id = c.last_insert_rowid();
    c.execute(
        "DELETE FROM storage_scans WHERE id NOT IN (SELECT id FROM storage_scans ORDER BY id DESC LIMIT ?1)",
        [KEEP],
    )?;
    Ok(id)
}

/// The newest row as stored; `parse` it after releasing the connection.
pub struct Row {
    id: i64,
    info: ScanInfo,
    tree_json: String,
    findings_json: String,
}

impl Row {
    pub fn parse(self) -> AppResult<Cached> {
        Ok(Cached {
            id: self.id,
            info: self.info,
            tree: serde_json::from_str(&self.tree_json)?,
            findings: serde_json::from_str(&self.findings_json)?,
        })
    }
}

pub fn latest_row(c: &Connection) -> AppResult<Option<Row>> {
    Ok(c
        .query_row(
            "SELECT id, started_at, finished_at, scanned_bytes, files, unreadable, tree_json, findings_json
             FROM storage_scans ORDER BY id DESC LIMIT 1",
            [],
            |r| {
                Ok(Row {
                    id: r.get(0)?,
                    info: ScanInfo {
                        started_at: r.get(1)?,
                        finished_at: r.get(2)?,
                        bytes: r.get::<_, i64>(3)?.max(0) as u64,
                        files: r.get::<_, i64>(4)?.max(0) as u64,
                        unreadable: r.get::<_, i64>(5)?.max(0) as u64,
                    },
                    tree_json: r.get(6)?,
                    findings_json: r.get(7)?,
                })
            },
        )
        .optional()?)
}

#[cfg(test)]
pub fn latest(c: &Connection) -> AppResult<Option<Cached>> {
    latest_row(c)?.map(Row::parse).transpose()
}

/// A cleaned-up tree and findings, encoded off the lock for `update`.
pub struct Patch {
    bytes: i64,
    tree_json: String,
    findings_json: String,
}

impl Patch {
    pub fn new(tree: &TreeNode, findings: &[Finding]) -> AppResult<Self> {
        Ok(Self {
            bytes: tree.bytes as i64,
            tree_json: serde_json::to_string(tree)?,
            findings_json: serde_json::to_string(findings)?,
        })
    }
}

/// Replace a row's tree and findings after a cleanup.
pub fn update(c: &Connection, id: i64, p: &Patch) -> AppResult<()> {
    c.execute(
        "UPDATE storage_scans SET tree_json = ?2, findings_json = ?3, scanned_bytes = ?4 WHERE id = ?1",
        rusqlite::params![id, p.tree_json, p.findings_json, p.bytes],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    
    use crate::modules::storage::model::Category;

    fn result(bytes: u64) -> ScanResult {
        ScanResult {
            tree: TreeNode {
                name: "~".into(),
                path: "/Users/o".into(),
                bytes,
                files: 3,
                category: Category::DevTools,
                newest: Some(5),
                is_dir: true,
                other: false,
                children: Vec::new(),
            },
            findings: vec![Finding {
                kind: "npm_cache".into(),
                path: "/Users/o/.npm/_cacache".into(),
                bytes: 7,
                files: 1,
                newest: None,
                project_newest: None,
                worktree: None,
            }],
            files: 3,
            unreadable: 1,
        }
    }

    #[test]
    fn save_load_update_and_prune() {
        let db = crate::modules::test_db();
        db.with(|c| {
            assert!(latest(c)?.is_none());
            for i in 0..5 {
                save(c, "2026-10-15T10:00:00Z", "2026-10-15T10:05:00Z", &encode(&result(100 + i))?)?;
            }
            let n: i64 = c.query_row("SELECT COUNT(*) FROM storage_scans", [], |r| r.get(0))?;
            assert_eq!(n, KEEP);
            let got = latest(c)?.unwrap();
            assert_eq!(got.info.bytes, 104);
            assert_eq!(got.info.unreadable, 1);
            assert_eq!(got.findings.len(), 1);
            let smaller = TreeNode { bytes: 50, ..got.tree.clone() };
            update(c, got.id, &Patch::new(&smaller, &[])?)?;
            let again = latest(c)?.unwrap();
            assert_eq!(again.info.bytes, 50);
            assert!(again.findings.is_empty());
            Ok(())
        })
        .unwrap();
    }
}
