//! Handoff notes: every finished run is snapshotted into `agents_handoffs`
//! (so history survives archiving, merging and worktree removal) and listed
//! per repo on the History page. Also the per-repo merge/handoff settings.
//!
//! Dossier never writes into a repository. When a repo turns on "Append
//! handoff to file", the agent is asked (via its system prompt) to append the
//! entry itself in the same commit.

use std::path::Path;

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::core::error::AppResult;
use crate::core::AppState;

use super::handoff_format::{check_handoff_path, default_handoff_path, handoff_markdown, Handoff};
use super::merge_store::{self, RepoMergeSettings};
use super::pr_format::MergeMethod;
use super::state::RunState;
use super::store;

const DEFAULT_LIMIT: i64 = 100;
const MAX_LIMIT: i64 = 500;

/// Snapshot every done/failed run that has no handoff yet. Idempotent.
pub fn sync_missing(c: &Connection) -> AppResult<usize> {
    let n = c.execute(
        "INSERT OR IGNORE INTO agents_handoffs(run_id, thread_id, repo_id, day, thread_title, model, state, prompt, summary,
           files_json, commits_json, insertions, deletions, pr_number, pr_url, ended_at)
         SELECT r.id, t.id, t.repo_id, date(r.ended_at, 'localtime'), t.title, t.model, r.state, r.prompt,
           COALESCE(r.result_text, r.error, ''), COALESCE(s.numstat_json, '[]'), COALESCE(s.commits_json, '[]'),
           COALESCE(s.insertions, 0), COALESCE(s.deletions, 0), m.pr_number, m.pr_url, r.ended_at
         FROM agents_runs r
         JOIN agents_threads t ON t.id = r.thread_id
         LEFT JOIN agents_summaries s ON s.run_id = r.id
         LEFT JOIN agents_thread_merge m ON m.thread_id = t.id
         WHERE r.state IN (?1, ?2) AND r.ended_at IS NOT NULL AND t.side_of_thread_id IS NULL
           AND NOT EXISTS (SELECT 1 FROM agents_handoffs h WHERE h.run_id = r.id)",
        params![RunState::Done.as_str(), RunState::Failed.as_str()],
    )?;
    Ok(n)
}

/// Link a thread's handoffs to its pull request once one exists.
pub fn attach_pr(c: &Connection, thread_id: &str, number: i64, url: &str) -> AppResult<()> {
    sync_missing(c)?;
    c.execute(
        "UPDATE agents_handoffs SET pr_number = ?2, pr_url = ?3 WHERE thread_id = ?1",
        params![thread_id, number, url],
    )?;
    Ok(())
}

fn handoff_from_row(r: &rusqlite::Row) -> rusqlite::Result<Handoff> {
    let files: String = r.get(9)?;
    let commits: String = r.get(10)?;
    Ok(Handoff {
        id: r.get(0)?,
        run_id: r.get(1)?,
        thread_id: r.get(2)?,
        repo_id: r.get(3)?,
        day: r.get(4)?,
        thread_title: r.get(5)?,
        model: r.get(6)?,
        state: r.get(7)?,
        prompt: r.get(8)?,
        files: serde_json::from_str(&files).unwrap_or_default(),
        commits: serde_json::from_str(&commits).unwrap_or_default(),
        insertions: r.get(11)?,
        deletions: r.get(12)?,
        pr_number: r.get(13)?,
        pr_url: r.get(14)?,
        ended_at: r.get(15)?,
        summary: r.get(16)?,
        markdown: String::new(),
    })
}

/// Newest first, with Markdown filled in.
pub fn list_for_repo(c: &Connection, repo_id: i64, limit: i64) -> AppResult<Vec<Handoff>> {
    let mut st = c.prepare(
        "SELECT id, run_id, thread_id, repo_id, day, thread_title, model, state, prompt, files_json, commits_json,
           insertions, deletions, pr_number, pr_url, ended_at, summary
         FROM agents_handoffs WHERE repo_id = ?1 ORDER BY ended_at DESC, id DESC LIMIT ?2",
    )?;
    let rows = st.query_map(params![repo_id, limit], handoff_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows.into_iter().map(|h| Handoff { markdown: handoff_markdown(&h), ..h }).collect())
}

/// The handoff file path when the repo has "Append handoff to file" on.
/// Until a repo's settings are saved, handoffs default to on when its root
/// already keeps a `masterinfo.md` log.
pub fn enabled_path(c: &Connection, repo_id: i64) -> Option<String> {
    let saved: bool = c
        .query_row("SELECT EXISTS(SELECT 1 FROM agents_repo_settings WHERE repo_id = ?1)", [repo_id], |r| r.get(0))
        .ok()?;
    if !saved {
        let repo = store::get_repo(c, repo_id).ok()?;
        return default_handoff_path(&super::repos::expand_home(&repo.path));
    }
    let s = merge_store::get_settings(c, repo_id).ok()?;
    (s.handoff_enabled && !s.handoff_path.trim().is_empty()).then_some(s.handoff_path)
}

#[tauri::command]
#[specta::specta]
pub async fn agents_handoffs_list(state: State<'_, AppState>, repo_id: i64, limit: Option<i64>) -> AppResult<Vec<Handoff>> {
    let limit = limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    state
        .db
        .call(move |c| {
            store::get_repo(c, repo_id)?;
            sync_missing(c)?;
            list_for_repo(c, repo_id, limit)
        })
        .await
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RepoSettingsView {
    pub settings: RepoMergeSettings,
    /// `masterinfo.md` when it exists in the repo root.
    pub suggested_path: Option<String>,
    /// Review feedback and conflicts on a thread's PR wake the thread.
    pub pr_watch: bool,
}

#[tauri::command]
#[specta::specta]
pub async fn agents_repo_merge_settings_get(state: State<'_, AppState>, repo_id: i64) -> AppResult<RepoSettingsView> {
    let (repo, settings, pr_watch) = state
        .db
        .call(move |c| Ok((store::get_repo(c, repo_id)?, merge_store::get_settings(c, repo_id)?, super::github_store::pr_watch_enabled(c, repo_id)?)))
        .await?;
    Ok(RepoSettingsView { settings, suggested_path: default_handoff_path(Path::new(&repo.path)), pr_watch })
}

/// The repo's PR watch switch (on by default).
#[tauri::command]
#[specta::specta]
pub async fn agents_repo_pr_watch_set(state: State<'_, AppState>, repo_id: i64, on: bool) -> AppResult<bool> {
    state
        .db
        .call(move |c| {
            store::get_repo(c, repo_id)?;
            super::github_store::set_pr_watch(c, repo_id, on)?;
            super::github_store::pr_watch_enabled(c, repo_id)
        })
        .await
}

#[derive(Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RepoSettingsInput {
    pub merge_method: MergeMethod,
    pub handoff_enabled: bool,
    pub handoff_path: String,
}

/// Validate settings input; an empty path is allowed only while handoffs are off.
pub fn validate_settings(repo_id: i64, input: RepoSettingsInput) -> AppResult<RepoMergeSettings> {
    let handoff_path = if input.handoff_enabled || !input.handoff_path.trim().is_empty() {
        check_handoff_path(&input.handoff_path)?
    } else {
        String::new()
    };
    Ok(RepoMergeSettings { repo_id, merge_method: input.merge_method, handoff_enabled: input.handoff_enabled, handoff_path })
}

#[tauri::command]
#[specta::specta]
pub async fn agents_repo_merge_settings_set(state: State<'_, AppState>, repo_id: i64, input: RepoSettingsInput) -> AppResult<RepoMergeSettings> {
    let settings = validate_settings(repo_id, input)?;
    state
        .db
        .call(move |c| {
            store::get_repo(c, repo_id)?;
            merge_store::put_settings(c, &settings)?;
            merge_store::get_settings(c, repo_id)
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::Db;
    

    fn db() -> Db {
        let db = crate::modules::test_db();
        db.with(|c| {
            c.execute("INSERT INTO agents_repos(name, path) VALUES ('r', '/tmp/r')", [])?;
            crate::modules::agents::testkit::Thread { title: "Fix login", ..Default::default() }.insert(c)?;
            c.execute(
                "INSERT INTO agents_runs(thread_id, prompt, state, ended_at, result_text)
                 VALUES ('t1', 'fix it', 'done', '2026-10-12T10:00:00.000Z', 'Fixed.'),
                        ('t1', 'again', 'working', NULL, NULL),
                        ('t1', 'stop', 'cancelled', '2026-10-12T11:00:00.000Z', NULL)",
                [],
            )?;
            c.execute(
                "INSERT INTO agents_summaries(run_id, files_changed, insertions, deletions, numstat_json, commits_json)
                 VALUES (1, 1, 3, 1, '[{\"path\":\"a.rs\",\"insertions\":3,\"deletions\":1}]', '[{\"sha\":\"abc\",\"subject\":\"fix: a\"}]')",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        db
    }

    #[test]
    fn snapshots_finished_runs_once() {
        db().with(|c| {
            assert_eq!(sync_missing(c)?, 1);
            assert_eq!(sync_missing(c)?, 0);
            let v = list_for_repo(c, 1, 10)?;
            assert_eq!(v.len(), 1);
            assert_eq!(v[0].summary, "Fixed.");
            assert_eq!(v[0].files[0].path, "a.rs");
            assert_eq!(v[0].day.len(), 10);
            assert!(v[0].markdown.contains("Fix login"));
            attach_pr(c, "t1", 9, "https://github.com/o/r/pull/9")?;
            let v = list_for_repo(c, 1, 10)?;
            assert_eq!(v[0].pr_number, Some(9));
            assert!(v[0].markdown.contains("PR #9"));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn handoff_survives_thread_archive_and_settings_validate() {
        db().with(|c| {
            sync_missing(c)?;
            c.execute("UPDATE agents_threads SET archived = 1", [])?;
            assert_eq!(list_for_repo(c, 1, 10)?.len(), 1);
            assert!(enabled_path(c, 1).is_none());
            let s = validate_settings(1, RepoSettingsInput { merge_method: MergeMethod::Squash, handoff_enabled: true, handoff_path: "masterinfo.md".into() })?;
            merge_store::put_settings(c, &s)?;
            assert_eq!(enabled_path(c, 1).as_deref(), Some("masterinfo.md"));
            Ok(())
        })
        .unwrap();
        assert!(validate_settings(1, RepoSettingsInput { merge_method: MergeMethod::Squash, handoff_enabled: true, handoff_path: "".into() }).is_err());
        let unknown = serde_json::json!({"mergeMethod": "ff", "handoffEnabled": false, "handoffPath": ""});
        assert!(serde_json::from_value::<RepoSettingsInput>(unknown).is_err(), "an unknown merge method never reaches the store");
        let merge: RepoSettingsInput = serde_json::from_value(serde_json::json!({"mergeMethod": "merge", "handoffEnabled": false, "handoffPath": ""})).unwrap();
        assert_eq!(validate_settings(1, merge).unwrap().merge_method, MergeMethod::Merge);
    }
}
