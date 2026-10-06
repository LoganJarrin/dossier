//! Registered repositories: seed, scan, and CRUD commands.

use std::path::{Path, PathBuf};

use rusqlite::params;
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

use super::git;
use super::model::{repo_from_row, Repo, REPO_COLS};
use super::routing::ModelChoice;
use super::AgentsState;

/// Settings keys Settings → Agents writes directly.
pub const DEFAULT_MODEL_KEY: &str = "agents.defaultModel";
pub const REPO_MODELS_KEY: &str = "agents.repoModels";
/// The permission mode the new-thread composer starts in (quick capture keeps its own).
pub const DEFAULT_PERMISSION_MODE_KEY: &str = "agents.defaultPermissionMode";
/// "enter" or "modEnter": which key sends from a composer.
pub const SEND_KEY_KEY: &str = "agents.sendKey";

/// Rules appended to every agent's system prompt, before the repo's own rules.
pub const GLOBAL_RULES: &str = "You are working unattended inside a dedicated git worktree created for this task. \
Rules: this machine has 8 GB of RAM, so run at most one heavy command at a time (builds, type checks, test suites). \
Never inspect machine-wide processes. Use conventional commits. Commit your work on the worktree branch before \
finishing. Do not push or open pull requests unless the prompt asks for it or you need a preview, and then ask for it \
through request_help rather than running git push or gh yourself. When the sandbox blocks something you need (pushing, deploying a \
preview, a local preview of the app (available even when the repository is not on Vercel), opening a pull request, \
reading GitHub data, signing in, changing a service's settings), do not look for workarounds: call the `request_help` \
tool from the dossier MCP server with the action and a clear reason, then finish your turn; Dossier resumes you with \
the result. Finish with a short summary of what you changed and anything the owner must verify.";

pub fn expand_home(p: &str) -> PathBuf {
    if let Some(rest) = p.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(p)
}

/// Insert the repos in the personal config whose paths are git checkouts,
/// once (when none are registered).
pub async fn seed_known(db: &Db) -> AppResult<()> {
    let mut rows = Vec::new();
    for s in &crate::core::personal::get().repos {
        let path = expand_home(&s.path);
        if path.join(".git").exists() || git::is_git_repo(&path).await {
            let branch = git::read_default_branch(&path).await;
            rows.push((s.name.clone(), path.to_string_lossy().to_string(), s.remote.clone(), branch, s.rules.clone()));
        }
    }
    db.call(move |c| {
        let seeded: i64 = c.query_row("SELECT COUNT(*) FROM agents_repos", [], |r| r.get(0))?;
        if seeded > 0 {
            return Ok(());
        }
        for (name, path, remote, branch, rules) in rows {
            c.execute(
                "INSERT OR IGNORE INTO agents_repos(name, path, remote, default_branch, rules) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![name, path, remote, branch, rules],
            )?;
        }
        Ok(())
    })
    .await
}

pub fn list_sync(c: &rusqlite::Connection) -> AppResult<Vec<Repo>> {
    let mut st = c.prepare(&format!("SELECT {REPO_COLS} FROM agents_repos ORDER BY name"))?;
    let v = st.query_map([], repo_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

/// Enabled repos as `(id, name)`, the most recently used first.
pub fn enabled_by_recent_use(c: &rusqlite::Connection) -> AppResult<Vec<(i64, String)>> {
    let mut st = c.prepare(
        "SELECT r.id, r.name FROM agents_repos r WHERE r.enabled = 1
         ORDER BY (SELECT MAX(t.created_at) FROM agents_threads t WHERE t.repo_id = r.id) DESC NULLS LAST, r.name",
    )?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// The model a new thread in `repo_id` starts with: the repo's own default
/// (`agents.repoModels[repo_id]`) when set, else `agents.defaultModel`; a
/// value that is not a known model means auto. The Composer uses the same rule.
pub fn default_model(c: &rusqlite::Connection, repo_id: i64) -> ModelChoice {
    let per_repo = crate::core::settings::value(c, REPO_MODELS_KEY)
        .and_then(|v| v.get(repo_id.to_string()).cloned())
        .filter(|v| !v.is_null());
    per_repo
        .or_else(|| crate::core::settings::value(c, DEFAULT_MODEL_KEY))
        .and_then(|v| v.as_str().and_then(|m| m.parse::<ModelChoice>().ok()))
        .unwrap_or_default()
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RepoScan {
    pub path: String,
    pub name: String,
    pub remote: Option<String>,
    pub default_branch: String,
}

fn check_name(name: &str) -> AppResult<()> {
    let ok = !name.is_empty()
        && name.len() <= 60
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if ok { Ok(()) } else { Err(AppError::invalid("repo names are 1–60 chars of letters, digits, '-', '_' or '.'")) }
}

fn check_text(label: &str, s: &str, max: usize) -> AppResult<()> {
    if s.len() > max { Err(AppError::invalid(format!("{label} is longer than {max} characters"))) } else { Ok(()) }
}

#[tauri::command]
#[specta::specta]
pub async fn agents_repos_list(state: State<'_, AppState>) -> AppResult<Vec<Repo>> {
    state.db.call(|c| list_sync(c)).await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_repo_scan(path: String) -> AppResult<RepoScan> {
    let p = expand_home(path.trim());
    if !p.is_dir() {
        return Err(AppError::invalid(format!("{} is not a directory", p.display())));
    }
    if !git::is_git_repo(&p).await {
        return Err(AppError::invalid(format!("{} is not a git repository", p.display())));
    }
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "repo".into());
    Ok(RepoScan {
        path: p.to_string_lossy().to_string(),
        name,
        remote: git::read_remote(&p).await,
        default_branch: git::read_default_branch(&p).await,
    })
}

#[derive(Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RepoInput {
    pub name: String,
    pub path: String,
    pub remote: Option<String>,
    pub default_branch: Option<String>,
    pub rules: Option<String>,
    pub setup_script: Option<String>,
    pub enabled: Option<bool>,
    pub remote_control: Option<bool>,
}

fn validate(input: &RepoInput) -> AppResult<PathBuf> {
    check_name(&input.name)?;
    check_text("rules", input.rules.as_deref().unwrap_or(""), 8000)?;
    check_text("setup script", input.setup_script.as_deref().unwrap_or(""), 4000)?;
    check_text("remote", input.remote.as_deref().unwrap_or(""), 200)?;
    let p = expand_home(input.path.trim());
    if !p.is_dir() {
        return Err(AppError::invalid(format!("{} is not a directory", p.display())));
    }
    Ok(p)
}

/// Bring the `claude remote-control` processes in line with the saved repos:
/// one per enabled repo with the toggle on, none for the rest. The repo
/// write is committed either way, so a failure is only logged; the next sync
/// (another repo change, Refresh, a restart) retries.
async fn resync_remote(agents: &AgentsState, db: &Db, after: &str) {
    if let Err(e) = agents.remote.sync(db).await {
        log::warn!("agents: remote-control sync after {after} failed: {e}");
    }
}

#[tauri::command]
#[specta::specta]
pub async fn agents_repo_add(state: State<'_, AppState>, agents: State<'_, AgentsState>, input: RepoInput) -> AppResult<Repo> {
    let p = validate(&input)?;
    if !git::is_git_repo(&p).await {
        return Err(AppError::invalid("that folder is not a git repository"));
    }
    let branch = match input.default_branch.clone().filter(|b| !b.trim().is_empty()) {
        Some(b) => b,
        None => git::read_default_branch(&p).await,
    };
    let remote = match input.remote.clone().filter(|r| !r.trim().is_empty()) {
        Some(r) => Some(r),
        None => git::read_remote(&p).await,
    };
    let path = p.to_string_lossy().to_string();
    let repo = state
        .db
        .call(move |c| {
            c.execute(
                "INSERT INTO agents_repos(name, path, remote, default_branch, rules, setup_script, enabled, remote_control)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    input.name.trim(),
                    path,
                    remote,
                    branch,
                    input.rules.unwrap_or_default(),
                    input.setup_script.unwrap_or_default(),
                    input.enabled.unwrap_or(true) as i64,
                    input.remote_control.unwrap_or(false) as i64
                ],
            )
            .map_err(|e| match e {
                rusqlite::Error::SqliteFailure(f, _) if f.extended_code == 2067 => AppError::Conflict("a repo with that name already exists".into()),
                other => other.into(),
            })?;
            super::store::get_repo(c, c.last_insert_rowid())
        })
        .await?;
    resync_remote(&agents, &state.db, "adding a repo").await;
    Ok(repo)
}

#[tauri::command]
#[specta::specta]
pub async fn agents_repo_update(state: State<'_, AppState>, agents: State<'_, AgentsState>, id: i64, input: RepoInput) -> AppResult<Repo> {
    let p = validate(&input)?;
    let path = p.to_string_lossy().to_string();
    let repo = state
        .db
        .call(move |c| {
            let cur = super::store::get_repo(c, id)?;
            c.execute(
                "UPDATE agents_repos SET name = ?2, path = ?3, remote = ?4, default_branch = ?5, rules = ?6,
                   setup_script = ?7, enabled = ?8, remote_control = ?9 WHERE id = ?1",
                params![
                    id,
                    input.name.trim(),
                    path,
                    input.remote.filter(|r| !r.trim().is_empty()).or(cur.remote),
                    input.default_branch.filter(|b| !b.trim().is_empty()).unwrap_or(cur.default_branch),
                    input.rules.unwrap_or(cur.rules),
                    input.setup_script.unwrap_or(cur.setup_script),
                    input.enabled.unwrap_or(cur.enabled) as i64,
                    input.remote_control.unwrap_or(cur.remote_control) as i64
                ],
            )?;
            super::store::get_repo(c, id)
        })
        .await?;
    resync_remote(&agents, &state.db, "updating a repo").await;
    Ok(repo)
}

#[tauri::command]
#[specta::specta]
pub async fn agents_repo_remove(state: State<'_, AppState>, agents: State<'_, AgentsState>, id: i64) -> AppResult<()> {
    state
        .db
        .call(move |c| {
            let live = super::queries::active_runs(c, super::queries::Scope::Repo(id))?;
            if live > 0 {
                return Err(AppError::Conflict("stop the running agents on this repo first".into()));
            }
            c.execute("DELETE FROM agents_repos WHERE id = ?1", [id])?;
            Ok(())
        })
        .await?;
    resync_remote(&agents, &state.db, "removing a repo").await;
    Ok(())
}

/// System prompt addition for a repo: global rules plus its own.
pub fn system_prompt_for(repo: &Repo) -> String {
    let mut s = String::from(GLOBAL_RULES);
    if !repo.rules.trim().is_empty() {
        s.push_str("\n\nRepository rules for ");
        s.push_str(&repo.name);
        s.push_str(": ");
        s.push_str(repo.rules.trim());
    }
    s
}

/// `system_prompt_for` plus the handoff-log rule when the repo has
/// "Append handoff to file" on. Called by the supervisor inside its DB call.
pub fn system_prompt_sync(c: &rusqlite::Connection, repo: &Repo) -> String {
    let base = system_prompt_for(repo);
    match super::handoff::enabled_path(c, repo.id) {
        Some(path) => format!("{base}\n\n{}", super::handoff_format::handoff_rule(&path)),
        None => base,
    }
}

pub fn repo_dir(repo: &Repo) -> &Path {
    Path::new(&repo.path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_home_only_touches_tilde_prefix() {
        let home = dirs::home_dir().unwrap();
        assert_eq!(expand_home("~/x"), home.join("x"));
        assert_eq!(expand_home("/abs/x"), PathBuf::from("/abs/x"));
    }

    #[test]
    fn name_validation() {
        assert!(check_name("notes-app").is_ok());
        assert!(check_name("bad name").is_err());
        assert!(check_name("").is_err());
    }

    #[test]
    fn a_repos_own_model_wins_over_the_global_default() {
        let db = crate::modules::test_db();
        db.with(|c| {
            assert_eq!(default_model(c, 1), ModelChoice::Auto);
            crate::core::settings::put(c, "agents.defaultModel", "opus")?;
            assert_eq!(default_model(c, 1), ModelChoice::Opus);
            crate::core::settings::put(c, "agents.repoModels", &serde_json::json!({"1": "fable", "2": "bogus", "3": null}))?;
            assert_eq!(default_model(c, 1), ModelChoice::Fable, "capture honours the repo's model like the Composer");
            assert_eq!(default_model(c, 2), ModelChoice::Auto, "an unknown model is auto, as in the Composer");
            assert_eq!(default_model(c, 3), ModelChoice::Opus);
            assert_eq!(default_model(c, 4), ModelChoice::Opus);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn enabled_repos_most_recently_used_first() {
        let db = crate::modules::test_db();
        db.with(|c| {
            let a = super::super::testkit::repo(c, "a", None)?;
            let b = super::super::testkit::repo(c, "b", None)?;
            super::super::testkit::repo(c, "off", None)?;
            c.execute("UPDATE agents_repos SET enabled = 0 WHERE name = 'off'", [])?;
            super::super::testkit::Thread { repo_id: b, ..Default::default() }.insert(c)?;
            assert_eq!(enabled_by_recent_use(c)?, vec![(b, "b".to_string()), (a, "a".to_string())]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn system_prompt_adds_handoff_rule_only_when_enabled() {
        let db = crate::modules::test_db();
        db.with(|c| {
            c.execute("INSERT INTO agents_repos(name, path, rules) VALUES ('r', '/tmp/r', 'Never deploy.')", [])?;
            let repo = super::super::store::get_repo(c, 1)?;
            let plain = system_prompt_sync(c, &repo);
            assert!(plain.ends_with("Never deploy."));
            c.execute("INSERT INTO agents_repo_settings(repo_id, handoff_enabled, handoff_path) VALUES (1, 1, 'masterinfo.md')", [])?;
            let with = system_prompt_sync(c, &repo);
            assert!(with.starts_with(&plain));
            assert!(with.contains("`masterinfo.md`"));
            Ok(())
        })
        .unwrap();
    }
}
