//! What Enter does in quick capture. Each mode goes through the owning
//! module's service functions (notes, agents, workouts) so their validation
//! and side effects apply; ambient only parses, picks and reports.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use super::capture::{self, Candidate, Mode, SetSpec};
use super::notify_changed;
use crate::core::error::{AppError, AppResult};
use crate::core::time::parse_day;
use crate::core::AppState;
use crate::modules::agents::repos;
use crate::modules::agents::state::DEFAULT_PERMISSION_MODE;
use crate::modules::agents::threads::{start_thread, StartInput};
use crate::modules::agents::AgentsState;
use crate::modules::notes::append::{append_to_daily, paragraph};
use crate::modules::notes::pages::{self, NewPage};
use crate::modules::workouts::log;
use crate::modules::workouts::model::SetEntry;
use crate::modules::workouts::view::day::{self as workout_day, ExerciseView};

const MAX_TEXT: usize = 10_000;

#[derive(Debug, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SubmitInput {
    /// The raw line, prefix included.
    pub text: String,
    /// Set when the mode was picked with Tab rather than typed as a prefix.
    pub mode: Option<Mode>,
    pub repo_id: Option<i64>,
    /// Chosen from a previous `choose` result.
    pub exercise_key: Option<String>,
    /// Local YYYY-MM-DD (the frontend owns "today").
    pub today: String,
}

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SubmitResult {
    /// "done", or "choose" when a set matched more than one exercise.
    pub status: &'static str,
    pub message: String,
    pub choices: Vec<Candidate>,
}

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RepoChoice {
    pub id: i64,
    pub name: String,
}

fn done(message: impl Into<String>) -> AppResult<SubmitResult> {
    Ok(SubmitResult { status: "done", message: message.into(), choices: Vec::new() })
}

/// Which mode a line goes to and the text without its prefix. A mode picked
/// with Tab wins; a typed prefix is still stripped.
pub fn resolve(text: &str, forced: Option<Mode>) -> (Mode, String) {
    let (typed, body) = capture::parse_mode(text);
    (forced.unwrap_or(typed), body.to_string())
}

pub async fn submit(app: &AppHandle, input: SubmitInput) -> AppResult<SubmitResult> {
    if input.text.len() > MAX_TEXT {
        return Err(AppError::invalid("That is too long for quick capture; open Dossier instead."));
    }
    parse_day(&input.today)?;
    let (mode, body) = resolve(&input.text, input.mode);
    if body.is_empty() {
        return Err(AppError::invalid("Type something first."));
    }
    match mode {
        Mode::Note => note(app, input.today, body).await,
        Mode::Agent => agent(app, body, input.repo_id).await,
        Mode::Workout => workout(app, input.today, &body, input.exercise_key).await,
    }
}

// ---------------------------------------------------------------- notes

async fn note(app: &AppHandle, today: String, body: String) -> AppResult<SubmitResult> {
    if let Some(title) = capture::page_title(&body) {
        let title = title.to_string();
        let new = NewPage { title: title.clone(), ..Default::default() };
        app.state::<AppState>().db.call(move |c| pages::create(c, new)).await?;
        notify_changed(app, "notes");
        return done(format!("Created the page “{title}”"));
    }
    // One database call reads and writes the page, so nothing written in
    // between can be lost.
    let blocks = vec![paragraph(&body)];
    app.state::<AppState>().db.call(move |c| append_to_daily(c, &today, &blocks)).await?;
    notify_changed(app, "notes");
    done("Added to today's note")
}

// ---------------------------------------------------------------- agents

/// Enabled repos, the most recently used first.
pub fn repo_choices(c: &rusqlite::Connection) -> AppResult<Vec<RepoChoice>> {
    Ok(repos::enabled_by_recent_use(c)?.into_iter().map(|(id, name)| RepoChoice { id, name }).collect())
}

async fn agent(app: &AppHandle, prompt: String, repo_id: Option<i64>) -> AppResult<SubmitResult> {
    let state = app.state::<AppState>();
    let db = &state.db;
    let choices = db.call(|c| repo_choices(c)).await?;
    let repo = match repo_id {
        Some(id) => choices.into_iter().find(|r| r.id == id).ok_or_else(|| AppError::invalid("That repository is not enabled."))?,
        None => choices.into_iter().next().ok_or_else(|| AppError::invalid("Add a repository in Settings first."))?,
    };
    let id = repo.id;
    let model = db.call(move |c| Ok(repos::default_model(c, id))).await?;
    let input = StartInput {
        repo_id: repo.id,
        prompt,
        model,
        permission_mode: DEFAULT_PERMISSION_MODE.into(),
        worktree_path: None,
        title: None,
        effort: None,
        attachments: Vec::new(),
        base_ref: None,
    };
    let agents = app.state::<AgentsState>();
    let thread = start_thread(&agents.app, db, &agents.supervisor, input).await?;
    done(format!("Started “{}” in {}", thread.title, repo.name))
}

// ---------------------------------------------------------------- workouts

pub fn candidate(e: &ExerciseView) -> Candidate {
    let next_index = e.entries.iter().find(|s| s.reps.is_none() && !s.skipped).map(|s| s.idx as i64);
    Candidate {
        key: e.key.clone(),
        name: e.display_name.clone(),
        alt_name: e.name.clone(),
        sets: e.sets,
        next_index,
        done: e.done,
        bodyweight: e.mode.is_bodyweight(),
    }
}

/// Pick the exercise and set index for `spec`, or the reason it cannot be logged.
#[derive(Debug)]
pub enum Pick<'a> {
    One(&'a Candidate, i64),
    Choose(Vec<Candidate>),
}

pub fn pick<'a>(cands: &'a [Candidate], spec: &SetSpec, key: Option<&str>) -> AppResult<Pick<'a>> {
    let chosen = match key {
        Some(k) => cands.iter().find(|c| c.key == k).ok_or_else(|| AppError::invalid("That exercise is not in today's workout."))?,
        None => {
            let m = capture::match_candidates(cands, &spec.query);
            match m.as_slice() {
                [] if spec.query.is_empty() => return Err(AppError::invalid("Every set in today's workout is already logged.")),
                [] => return Err(AppError::invalid(format!("No exercise in today's workout matches “{}”.", spec.query))),
                [one] => *one,
                many => return Ok(Pick::Choose(many.iter().map(|c| (*c).clone()).collect())),
            }
        }
    };
    let index = chosen
        .next_index
        .ok_or_else(|| AppError::invalid(format!("All {} sets of {} are already logged.", chosen.sets, chosen.name)))?;
    if spec.weight.is_none() && !chosen.bodyweight {
        return Err(AppError::invalid(format!("{} needs a weight, like “80x8”.", chosen.name)));
    }
    Ok(Pick::One(chosen, index))
}

async fn workout(app: &AppHandle, today: String, body: &str, key: Option<String>) -> AppResult<SubmitResult> {
    let spec = capture::parse_set(body).map_err(AppError::Invalid)?;
    let date = today.clone();
    let day = app.state::<AppState>().db.call(move |c| workout_day::load(c, &date, &date)).await?;
    if day.rest || day.exercises.is_empty() {
        return Err(AppError::invalid("Today is a rest day, so there is no set to log."));
    }
    let cands: Vec<Candidate> = day.exercises.iter().filter(|e| !e.skipped).map(candidate).collect();
    let (ex, index) = match pick(&cands, &spec, key.as_deref())? {
        Pick::Choose(choices) => {
            return Ok(SubmitResult { status: "choose", message: "Which exercise?".into(), choices });
        }
        Pick::One(c, i) => (c.clone(), i),
    };
    let (key, entry) = (ex.key.clone(), SetEntry { weight: spec.weight, reps: Some(spec.reps), skipped: false });
    app.state::<AppState>().db.call(move |c| log::log_set(c, &today, &key, index, &entry)).await?;
    notify_changed(app, "workouts");
    done(format!("Logged {} set {} of {}: {}", ex.name, index + 1, ex.sets, capture::describe_set(&spec)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_mode_wins_and_prefixes_are_stripped() {
        assert_eq!(resolve("> fix it", None), (Mode::Agent, "fix it".into()));
        assert_eq!(resolve("fix it", Some(Mode::Agent)), (Mode::Agent, "fix it".into()));
        assert_eq!(resolve("! bench 80x8", Some(Mode::Workout)), (Mode::Workout, "bench 80x8".into()));
        assert_eq!(resolve("  buy milk ", None), (Mode::Note, "buy milk".into()));
    }

    fn cand(key: &str, next: Option<i64>, bodyweight: bool) -> Candidate {
        Candidate { key: key.into(), name: key.into(), alt_name: key.into(), sets: 3, next_index: next, done: 0, bodyweight }
    }

    fn spec(q: &str, w: Option<f64>) -> SetSpec {
        SetSpec { query: q.into(), weight: w, added: false, reps: 8 }
    }

    #[test]
    fn picks_the_next_empty_set_and_explains_failures() {
        let c = vec![cand("bench", Some(1), false), cand("dips", Some(0), true), cand("squat", None, false), cand("bench_row", Some(0), false)];
        match pick(&c, &spec("bench", Some(80.0)), None).unwrap() {
            Pick::One(ex, i) => assert_eq!((ex.key.as_str(), i), ("bench", 1)),
            Pick::Choose(_) => panic!("exact name should win"),
        }
        assert!(matches!(pick(&c, &spec("dips", None), None).unwrap(), Pick::One(_, 0)));
        assert!(pick(&c, &spec("bench", None), None).unwrap_err().to_string().contains("needs a weight"));
        assert!(pick(&c, &spec("squat", Some(100.0)), None).unwrap_err().to_string().contains("already logged"));
        assert!(pick(&c, &spec("deadlift", Some(100.0)), None).unwrap_err().to_string().contains("matches"));
        match pick(&c, &spec("b", Some(60.0)), None).unwrap() {
            Pick::Choose(v) => assert_eq!(v.len(), 2),
            Pick::One(..) => panic!("'b' is ambiguous"),
        }
        assert!(matches!(pick(&c, &spec("b", Some(60.0)), Some("bench_row")).unwrap(), Pick::One(_, 0)));
        assert!(matches!(pick(&c, &spec("", Some(60.0)), None).unwrap(), Pick::One(ex, 1) if ex.key == "bench"));
    }
}
