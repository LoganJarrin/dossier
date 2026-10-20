//! Which repository an email belongs to. Each registered repository is read
//! once in a while for the Sentry and Vercel project names it declares
//! (`SENTRY_PROJECT=…`, `sentry.properties`, the Sentry `project:` in a
//! Next config, `sentry.io/…/projects/<slug>` links, `.vercel/project.json`).
//! An email then goes to the repository whose projects it names most, with
//! the rule's own project map first. The rule's repository is the fallback
//! only for emails that name no project; one naming a project no repository
//! declares is left unmapped.
//! When two repositories declare the same project (an archived copy and the
//! live one), the one with the newest commit wins.

use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use regex::Regex;

use super::extract::Facts;
use super::model::Rule;
use crate::core::db::Db;
use crate::core::error::AppResult;
use crate::modules::agents::repos as agents_repos;

/// Repositories are re-read after this long.
const INDEX_TTL: Duration = Duration::from_secs(30 * 60);
/// A project named by the email's subject (the Sentry short id, the Vercel
/// project) outweighs any number of mentions in the body.
const NAMED_WEIGHT: usize = 1_000;

static SENTRY_ENV: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)SENTRY_PROJECT["']?\s*[=:]\s*["']?([a-z0-9][a-z0-9_-]+)"#).expect("sentry env")
});
static SENTRY_PROPS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)defaults\.project\s*=\s*([a-z0-9][a-z0-9_-]+)").expect("sentry props"));
static SENTRY_URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)sentry\.io/(?:organizations/[a-z0-9_-]+/)?projects/([a-z0-9][a-z0-9_-]+)").expect("sentry url")
});
/// `project: "fitness-web"` — only read from Sentry and Next config files.
static CONFIG_PROJECT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)\bproject\s*:\s*["']([a-z0-9][a-z0-9_-]+)["']"#).expect("config project"));

/// What one repository declares.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RepoSigns {
    pub repo_id: i64,
    /// Lowercased repository name.
    pub name: String,
    /// Lowercased Sentry and Vercel project names.
    pub projects: Vec<String>,
    /// Unix time of the newest commit (0 when unknown).
    pub last_commit: i64,
}

/// Everything routing needs besides the rule: the repositories and the full
/// text of emails whose subject names no project (digests, weekly reports).
#[derive(Debug, Clone, Default)]
pub struct Routing {
    pub repos: Vec<RepoSigns>,
    /// Message id → body text.
    pub bodies: HashMap<String, String>,
}

impl Routing {
    pub fn body(&self, message_id: &str) -> &str {
        self.bodies.get(message_id).map(String::as_str).unwrap_or("")
    }
}

/// The chosen repository and a one-line reason the agent and owner can read.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    pub repo_id: i64,
    pub why: String,
}

fn push_unique(out: &mut Vec<String>, value: &str) {
    let v = value.to_ascii_lowercase();
    if !out.contains(&v) {
        out.push(v);
    }
}

/// Project names from `git grep` output lines (`path:text`).
pub fn projects_from_grep(output: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in output.lines() {
        let (path, text) = line.split_once(':').unwrap_or(("", line));
        let config = {
            let p = path.to_ascii_lowercase();
            p.contains("sentry") || p.contains("next.config")
        };
        let mut found: Vec<&Regex> = vec![&SENTRY_ENV, &SENTRY_PROPS, &SENTRY_URL];
        if config {
            found.push(&CONFIG_PROJECT);
        }
        for re in found {
            for c in re.captures_iter(text) {
                push_unique(&mut out, &c[1]);
            }
        }
    }
    out
}

/// `projectName` from `.vercel/project.json`.
pub fn vercel_project(json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    v.get("projectName")?.as_str().filter(|s| !s.is_empty()).map(str::to_ascii_lowercase)
}

fn git(path: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").arg("-C").arg(path).args(args).output().ok()?;
    // git grep exits 1 when nothing matched; that is still an answer.
    (out.status.success() || out.status.code() == Some(1)).then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn read_signs(repo_id: i64, name: &str, path: &Path) -> RepoSigns {
    let mut projects = Vec::new();
    if path.is_dir() {
        let general = ["grep", "-I", "-i", "-E", "--max-count=20", r"SENTRY_PROJECT|defaults\.project|sentry\.io/"];
        let config = ["grep", "-I", "-i", "-E", "--max-count=20", r"project[[:space:]]*:", "--", "*sentry*", "*next.config*"];
        for args in [&general[..], &config[..]] {
            for p in git(path, args).map(|o| projects_from_grep(&o)).unwrap_or_default() {
                push_unique(&mut projects, &p);
            }
        }
        if let Some(p) = std::fs::read_to_string(path.join(".vercel/project.json")).ok().and_then(|j| vercel_project(&j)) {
            push_unique(&mut projects, &p);
        }
    }
    let last_commit = git(path, &["log", "-1", "--format=%ct"]).and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    RepoSigns { repo_id, name: name.to_ascii_lowercase(), projects, last_commit }
}

static INDEX: LazyLock<Mutex<Option<(Instant, Vec<RepoSigns>)>>> = LazyLock::new(|| Mutex::new(None));

/// The repositories' declared projects, re-read every 30 minutes.
pub async fn repo_index(db: &Db) -> AppResult<Vec<RepoSigns>> {
    if let Ok(g) = INDEX.lock() {
        if let Some((at, repos)) = g.as_ref() {
            if at.elapsed() < INDEX_TTL {
                return Ok(repos.clone());
            }
        }
    }
    let repos = db.call(|c| agents_repos::list_sync(c)).await?;
    let signs = tokio::task::spawn_blocking(move || {
        repos.iter().filter(|r| r.enabled).map(|r| read_signs(r.id, &r.name, Path::new(&r.path))).collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    if let Ok(mut g) = INDEX.lock() {
        *g = Some((Instant::now(), signs.clone()));
    }
    Ok(signs)
}

/// The project names an email's subject gives directly.
pub fn named_projects(facts: &Facts) -> Vec<String> {
    let named = match facts {
        Facts::Sentry(s) => s.project.clone(),
        Facts::Vercel(v) => v.project.clone(),
        Facts::Generic => None,
    };
    named.into_iter().map(|p| p.to_ascii_lowercase()).collect()
}

fn word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Times `needle` appears in `hay` as a whole name ("fitness-ios" counts in
/// "FITNESS-IOS-3" but not in "xfitness-ios"). Both lowercased.
pub fn mentions(hay: &str, needle: &str) -> usize {
    if needle.is_empty() {
        return 0;
    }
    hay.match_indices(needle)
        .filter(|(i, _)| {
            let before = hay[..*i].chars().next_back();
            let after = hay[i + needle.len()..].chars().next();
            !before.is_some_and(|c| word_char(c) || c == '-') && !after.is_some_and(word_char)
        })
        .count()
}

fn plural_repos(n: usize) -> String {
    if n == 1 { String::new() } else { format!(" (the most recently active of {n} that use it)") }
}

/// Pick the repository for one email. `text` is the subject, snippet and any
/// body, in any case.
pub fn route(rule: &Rule, facts: &Facts, text: &str, repos: &[RepoSigns]) -> Option<Route> {
    let named = named_projects(facts);
    for p in &named {
        if let Some(id) = rule.project_repos.get(p) {
            return Some(Route { repo_id: *id, why: format!("project {p} is mapped to it in this automation") });
        }
    }
    let hay = text.to_lowercase();
    let mut names: Vec<&String> = repos.iter().flat_map(|r| r.projects.iter()).chain(rule.project_repos.keys()).collect();
    names.sort();
    names.dedup();
    // The most-named project; ties go to the alphabetically first.
    let best = names
        .into_iter()
        .map(|p| (p, mentions(&hay, p) + if named.contains(p) { NAMED_WEIGHT } else { 0 }))
        .filter(|(_, score)| *score > 0)
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(a.0)));
    if let Some((p, _)) = best {
        if let Some(id) = rule.project_repos.get(p) {
            return Some(Route { repo_id: *id, why: format!("the email names project {p}, which this automation maps to it") });
        }
        let owners: Vec<&RepoSigns> = repos.iter().filter(|r| r.projects.contains(p)).collect();
        let n = owners.len();
        if let Some(r) = owners.into_iter().max_by_key(|r| r.last_commit) {
            return Some(Route { repo_id: r.repo_id, why: format!("the email names project {p}, which this repository is set up for{}", plural_repos(n)) });
        }
    }
    for p in &named {
        if let Some(r) = repos.iter().find(|r| &r.name == p) {
            return Some(Route { repo_id: r.repo_id, why: format!("project {p} has the same name as this repository") });
        }
    }
    // A project nobody here owns (a repository Dossier doesn't have) is
    // skipped, not sent to a repository that can't hold its code.
    if !named.is_empty() {
        return None;
    }
    rule.repo_id.map(|id| Route { repo_id: id, why: "the email names no project, so this is the automation's default".into() })
}

#[cfg(test)]
#[path = "routing_tests.rs"]
mod tests;
