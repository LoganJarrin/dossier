//! Git activity across registered repos, pull requests via `gh`, and the poller
//! that records `claude/*` branches from cloud sessions.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{Duration as CDuration, Local};
use rusqlite::params;
use serde::Deserialize;
use tauri::State;

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;
use crate::core::AppState;

use super::git::{git, parse_numstat};
use super::model::{ActivityDay, GitActivity, PullRequest, Repo};
use super::repos;
use super::AgentsState;

const PR_TTL: Duration = Duration::from_secs(120);
const GH_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Default, Clone)]
pub struct PrCache {
    inner: Arc<Mutex<Option<(Instant, Vec<PullRequest>)>>>,
    login: Arc<Mutex<Option<String>>>,
}

/// Commits per day across repos for the last `days` days, newest last.
pub async fn activity(repos: &[Repo], days: i64) -> GitActivity {
    let since = format!("{} days ago", days);
    let today = Local::now().date_naive();
    let mut per_day: BTreeMap<String, Vec<(String, i64)>> = BTreeMap::new();
    for i in (0..days).rev() {
        let d = today - CDuration::days(i);
        per_day.insert(d.format("%Y-%m-%d").to_string(), Vec::new());
    }
    let (mut total, mut ins, mut del) = (0, 0, 0);
    for repo in repos.iter().filter(|r| r.enabled) {
        let dir = Path::new(&repo.path);
        let log = git(dir, &["log", super::checkpoints::EXCLUDE_FROM_ALL, "--all", "--since", &since, "--format=%ad", "--date=short"]).await.unwrap_or_default();
        let mut counts: BTreeMap<&str, i64> = BTreeMap::new();
        for line in log.lines().map(str::trim).filter(|l| !l.is_empty()) {
            *counts.entry(line).or_default() += 1;
        }
        for (day, n) in counts {
            total += n;
            if let Some(v) = per_day.get_mut(day) {
                v.push((repo.name.clone(), n));
            }
        }
        let numstat = git(dir, &["log", super::checkpoints::EXCLUDE_FROM_ALL, "--all", "--since", &since, "--format=", "--numstat"]).await.unwrap_or_default();
        for e in parse_numstat(&numstat) {
            ins += e.insertions.unwrap_or(0);
            del += e.deletions.unwrap_or(0);
        }
    }
    GitActivity {
        days: per_day
            .into_iter()
            .map(|(day, per_repo)| ActivityDay { total: per_repo.iter().map(|r| r.1).sum(), day, per_repo })
            .collect(),
        total_commits: total,
        insertions: ins,
        deletions: del,
    }
}

#[tauri::command]
#[specta::specta]
pub async fn agents_git_activity(state: State<'_, AppState>, days: Option<i64>) -> AppResult<GitActivity> {
    let days = days.unwrap_or(14).clamp(1, 90);
    let repos = state.db.call(|c| repos::list_sync(c)).await?;
    Ok(activity(&repos, days).await)
}

#[derive(Deserialize)]
struct GhPr {
    number: i64,
    title: String,
    state: String,
    #[serde(default)]
    author: Option<GhAuthor>,
    #[serde(default, rename = "isDraft")]
    is_draft: bool,
    #[serde(default, rename = "reviewDecision")]
    review_decision: Option<String>,
    #[serde(default, rename = "headRefName")]
    head_ref_name: String,
    url: String,
    #[serde(default, rename = "updatedAt")]
    updated_at: String,
}

#[derive(Deserialize)]
struct GhAuthor {
    #[serde(default)]
    login: String,
}

/// Parse `gh pr list --json …` output for one repo.
pub fn parse_prs(json: &str, repo: &Repo, me: Option<&str>) -> Vec<PullRequest> {
    let items: Vec<GhPr> = serde_json::from_str(json).unwrap_or_default();
    items
        .into_iter()
        .map(|p| {
            let author = p.author.map(|a| a.login).unwrap_or_default();
            PullRequest {
                repo_id: repo.id,
                repo_name: repo.name.clone(),
                number: p.number,
                title: p.title,
                state: p.state,
                mine: me.map(|m| m.eq_ignore_ascii_case(&author)).unwrap_or(false),
                author,
                is_draft: p.is_draft,
                review_decision: p.review_decision.filter(|s| !s.is_empty()),
                head_ref_name: p.head_ref_name,
                url: p.url,
                updated_at: p.updated_at,
            }
        })
        .collect()
}

async fn gh_login(cache: &PrCache) -> Option<String> {
    if let Some(l) = cache.login.lock().ok().and_then(|l| l.clone()) {
        return Some(l);
    }
    let out = crate::core::proc::run("gh", Path::new("/"), &["api", "user", "-q", ".login"], GH_TIMEOUT).await.ok()?;
    let login = out.trim().to_string();
    if login.is_empty() {
        return None;
    }
    if let Ok(mut l) = cache.login.lock() {
        *l = Some(login.clone());
    }
    Some(login)
}

pub async fn fetch_prs(repos: &[Repo], cache: &PrCache) -> AppResult<Vec<PullRequest>> {
    let me = gh_login(cache).await;
    let mut all = Vec::new();
    let mut failures = Vec::new();
    for repo in repos.iter().filter(|r| r.enabled) {
        let Some(remote) = repo.remote.as_deref().filter(|r| r.contains('/') && !r.contains("://")) else { continue };
        let args = ["pr", "list", "--repo", remote, "--state", "open", "--json",
            "number,title,state,author,isDraft,reviewDecision,headRefName,url,updatedAt", "--limit", "20"];
        match crate::core::proc::run("gh", Path::new(&repo.path), &args, GH_TIMEOUT).await {
            Ok(json) => all.extend(parse_prs(&json, repo, me.as_deref())),
            Err(e) => failures.push(format!("{}: {e}", repo.name)),
        }
    }
    if all.is_empty() && !failures.is_empty() {
        return Err(AppError::External(format!("gh could not list pull requests ({})", failures[0])));
    }
    all.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    if let Ok(mut c) = cache.inner.lock() {
        *c = Some((Instant::now(), all.clone()));
    }
    Ok(all)
}

#[tauri::command]
#[specta::specta]
pub async fn agents_pull_requests(state: State<'_, AppState>, agents: State<'_, AgentsState>, force: Option<bool>) -> AppResult<Vec<PullRequest>> {
    if !force.unwrap_or(false) {
        if let Some((at, v)) = agents.prs.inner.lock().ok().and_then(|c| c.clone()) {
            if at.elapsed() < PR_TTL {
                return Ok(v);
            }
        }
    }
    let repos = state.db.call(|c| repos::list_sync(c)).await?;
    fetch_prs(&repos, &agents.prs).await
}

/// `git ls-remote --heads` output → branch names.
pub fn parse_ls_remote_heads(s: &str) -> Vec<String> {
    s.lines()
        .filter_map(|l| l.split_whitespace().nth(1))
        .filter_map(|r| r.strip_prefix("refs/heads/"))
        .map(str::to_string)
        .collect()
}

/// A hook session that has said nothing for this long is treated as ended
/// (its process was killed, so no SessionEnd hook ever came).
const HOOK_SESSION_TTL_HOURS: i64 = 6;

/// End hook sessions that went quiet without a SessionEnd.
pub fn expire_hook_sessions(c: &rusqlite::Connection, now: chrono::DateTime<chrono::Utc>) -> AppResult<usize> {
    let cutoff = (now - chrono::Duration::hours(HOOK_SESSION_TTL_HOURS)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    Ok(c.execute(
        "UPDATE agents_remote_sessions SET state = 'ended'
         WHERE source = 'hook' AND state IN ('active', 'needs_you', 'notified') AND updated_at < ?1",
        [cutoff],
    )?)
}

/// Record `claude/*` branches and the user's open PRs from cloud sessions as
/// remote sessions with source `gh`.
pub async fn poll_cloud(db: &Db, cache: &PrCache) -> AppResult<()> {
    poll_cloud_changed(db, cache).await.map(|_| ())
}

/// What the session list shows of each row, `updated_at` left out (every
/// poll bumps it on every row it sees).
fn sessions_shown(c: &rusqlite::Connection) -> AppResult<Vec<String>> {
    let mut st = c.prepare(
        "SELECT source || '|' || session_id || '|' || quote(repo_id) || '|' || quote(title) || '|' || quote(state) || '|' || quote(url)
         FROM agents_remote_sessions ORDER BY source, session_id",
    )?;
    let rows = st.query_map([], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?;
    Ok(rows)
}

/// `poll_cloud`, saying whether the remote session list changed.
pub async fn poll_cloud_changed(db: &Db, cache: &PrCache) -> AppResult<bool> {
    let repos = db.call(|c| repos::list_sync(c)).await?;
    // When gh fails, branches keep the state they had instead of all turning into "branch".
    let (prs, prs_known) = match fetch_prs(&repos, cache).await {
        Ok(p) => (p, true),
        Err(e) => {
            log::info!("agents: reading open PRs failed, keeping the last known state: {e}");
            (Vec::new(), false)
        }
    };
    let mut rows: Vec<(i64, String, Option<String>, Option<String>, String)> = Vec::new();
    for repo in repos.iter().filter(|r| r.enabled && r.remote.is_some()) {
        let out = git(Path::new(&repo.path), &["ls-remote", "--heads", "origin", "claude/*"]).await.unwrap_or_default();
        for branch in parse_ls_remote_heads(&out) {
            let pr = prs.iter().find(|p| p.repo_id == repo.id && p.head_ref_name == branch);
            rows.push((repo.id, branch.clone(), pr.map(|p| p.title.clone()), pr.map(|p| p.url.clone()), if pr.is_some() { "pr_open".into() } else { "branch".into() }));
        }
    }
    db.call(move |c| {
        let before = sessions_shown(c)?;
        let now = now_rfc3339();
        for (repo_id, branch, title, url, state) in rows {
            c.execute(
                "INSERT INTO agents_remote_sessions(source, session_id, repo_id, branch, title, state, url, updated_at)
                 VALUES ('gh', ?1, ?2, ?1, ?3, ?4, ?5, ?6)
                 ON CONFLICT(source, session_id) DO UPDATE SET repo_id = excluded.repo_id, title = COALESCE(excluded.title, title),
                   state = CASE WHEN ?7 = 1 THEN excluded.state ELSE state END, url = COALESCE(excluded.url, url),
                   updated_at = excluded.updated_at",
                params![branch, repo_id, title, state, url, now, prs_known as i64],
            )?;
        }
        expire_hook_sessions(c, chrono::Utc::now())?;
        Ok(sessions_shown(c)? != before)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> Repo {
        Repo { id: 7, name: "habits".into(), path: "/tmp/p".into(), remote: Some("octo-dev/habits".into()), default_branch: "main".into(), rules: String::new(), setup_script: String::new(), enabled: true, remote_control: false, created_at: String::new() }
    }

    #[test]
    fn the_session_list_ignores_seen_times() {
        let db = crate::modules::test_db();
        db.with(|c| {
            c.execute("INSERT INTO agents_remote_sessions(source, session_id, state, updated_at) VALUES ('gh', 'claude/x', 'branch', '2026-11-01T00:00:00.000Z')", [])?;
            let before = sessions_shown(c)?;
            c.execute("UPDATE agents_remote_sessions SET updated_at = '2026-11-02T00:00:00.000Z'", [])?;
            assert_eq!(sessions_shown(c)?, before, "a newer seen time alone is no change");
            c.execute("UPDATE agents_remote_sessions SET state = 'pr_open'", [])?;
            assert_ne!(sessions_shown(c)?, before);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn quiet_hook_sessions_end() {
        let db = crate::modules::test_db();
        db.with(|c| {
            c.execute_batch(
                "INSERT INTO agents_remote_sessions(source, session_id, state, updated_at) VALUES
                   ('hook', 'old', 'needs_you', '2026-11-07T01:00:00.000Z'),
                   ('hook', 'recent', 'active', '2026-11-07T09:00:00.000Z'),
                   ('gh', 'claude/x', 'pr_open', '2026-11-01T00:00:00.000Z');",
            )?;
            let now = chrono::DateTime::parse_from_rfc3339("2026-11-07T10:00:00Z").unwrap().with_timezone(&chrono::Utc);
            assert_eq!(expire_hook_sessions(c, now)?, 1);
            let state = |id: &str| c.query_row("SELECT state FROM agents_remote_sessions WHERE session_id = ?1", [id], |r| r.get::<_, String>(0));
            assert_eq!((state("old")?, state("recent")?, state("claude/x")?), ("ended".into(), "active".into(), "pr_open".into()));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn parses_gh_pr_json() {
        let json = r#"[{"number":4,"title":"Add x","state":"OPEN","author":{"login":"Octo-Dev"},"isDraft":false,"reviewDecision":"","headRefName":"claude/add-x","url":"https://github.com/x/4","updatedAt":"2026-10-01T00:00:00Z"}]"#;
        let v = parse_prs(json, &repo(), Some("octo-dev"));
        assert_eq!(v.len(), 1);
        assert!(v[0].mine);
        assert!(v[0].review_decision.is_none());
        assert!(parse_prs("garbage", &repo(), None).is_empty());
    }

    #[test]
    fn ls_remote_heads() {
        let v = parse_ls_remote_heads("abc\trefs/heads/claude/one\ndef\trefs/heads/claude/two\n");
        assert_eq!(v, vec!["claude/one", "claude/two"]);
    }
}
