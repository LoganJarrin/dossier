//! Thread titles: the owner's rename, where a title came from, and the short
//! model-written title a thread gets after its first run (or on "Regenerate
//! title"). An automatic title never replaces one the owner chose.

use rusqlite::{params, Connection, OptionalExtension};
use tauri::{AppHandle, State};

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::llm::LlmOptions;
use crate::core::llm_guard;
use crate::core::AppState;

use super::lifecycle;
use super::model::Thread;
use super::store;
use super::AgentsState;

/// The first line of the first prompt (`threads::derive_title`).
pub const SOURCE_PROMPT: &str = "prompt";
/// Written by the model after the first run, or on "Regenerate title".
pub const SOURCE_AI: &str = "ai";
/// Typed by the owner, or given by the caller that started the thread.
pub const SOURCE_USER: &str = "user";

pub const MAX_TITLE_CHARS: usize = 120;

/// A title the owner typed, trimmed; 1–120 characters.
pub fn check_rename(title: &str) -> AppResult<String> {
    let t = title.trim();
    if t.is_empty() {
        return Err(AppError::invalid("a thread title can't be empty"));
    }
    if t.chars().count() > MAX_TITLE_CHARS {
        return Err(AppError::invalid(format!("a thread title is at most {MAX_TITLE_CHARS} characters")));
    }
    Ok(t.to_string())
}

const MAX_AI_WORDS: usize = 6;
const MAX_AI_CHARS: usize = 60;
const PROMPT_CHARS: usize = 2_000;
const RESULT_CHARS: usize = 1_500;

pub const SYSTEM: &str = "You name coding-agent threads for a sidebar. Reply with one short title of at most six words saying what the task is about, in sentence case. No quotes, no prefix such as 'Title:', and no punctuation at the end. Reply with the title only.";

/// The model's answer cut down to a title: first line, no wrapping quotes or
/// "Title:" prefix, at most six words and 60 characters, no closing
/// punctuation. Empty when nothing usable is left.
pub fn clean(text: &str) -> String {
    const WRAP: &[char] = &['"', '\'', '“', '”', '‘', '’', '`', '*', '#', '_'];
    const TAIL: &[char] = &['.', ',', ';', ':', '!', '?', '-', '–', '—', '…', '"', '\'', '“', '”', '‘', '’', '`', '*', '_', '(', '['];
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    let line = line.trim_matches(|c: char| WRAP.contains(&c) || c.is_whitespace());
    let line = match line.get(..6) {
        Some(p) if p.eq_ignore_ascii_case("title:") => &line[6..],
        _ => line,
    };
    let line = line.trim_matches(|c: char| WRAP.contains(&c) || c.is_whitespace());
    let words: Vec<&str> = line.split_whitespace().take(MAX_AI_WORDS).collect();
    let mut title = String::new();
    for w in words {
        let sep = usize::from(!title.is_empty());
        if title.chars().count() + sep + w.chars().count() > MAX_AI_CHARS {
            if title.is_empty() {
                title = w.chars().take(MAX_AI_CHARS).collect();
            }
            break;
        }
        if sep == 1 {
            title.push(' ');
        }
        title.push_str(w);
    }
    title.trim_end_matches(|c: char| TAIL.contains(&c) || c.is_whitespace()).to_string()
}

/// What the model reads: the first prompt and what the agent last reported.
pub fn facts(prompt: &str, result: Option<&str>) -> String {
    let prompt: String = prompt.trim().chars().take(PROMPT_CHARS).collect();
    match result.map(str::trim).filter(|r| !r.is_empty()) {
        Some(r) => format!("The task the owner gave the agent:\n{prompt}\n\nWhat the agent reported when it finished:\n{}", r.chars().take(RESULT_CHARS).collect::<String>()),
        None => format!("The task the owner gave the agent:\n{prompt}"),
    }
}

/// The thread's first prompt and newest result, when a title should be
/// generated: always for `force`; otherwise only when `run_id` is the thread's
/// first run and its title still comes from the prompt.
pub fn title_inputs(c: &Connection, thread_id: &str, run_id: Option<i64>, force: bool) -> AppResult<Option<(String, Option<String>)>> {
    let row: Option<(String, Option<i64>)> = c
        .query_row("SELECT title_source, (SELECT MIN(id) FROM agents_runs WHERE thread_id = t.id) FROM agents_threads t WHERE t.id = ?1", [thread_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let (source, first) = row.ok_or_else(|| AppError::not_found("thread"))?;
    let Some(first) = first else { return Ok(None) };
    if !force && (source != SOURCE_PROMPT || run_id != Some(first)) {
        return Ok(None);
    }
    let prompt: String = c.query_row("SELECT prompt FROM agents_runs WHERE id = ?1", [first], |r| r.get(0))?;
    let result: Option<String> = c
        .query_row(
            "SELECT result_text FROM agents_runs WHERE thread_id = ?1 AND result_text IS NOT NULL AND result_text != '' ORDER BY id DESC LIMIT 1",
            [thread_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(Some((prompt, result)))
}

/// Save a model-written title. Without `force` it only replaces a title that
/// came from the prompt or an earlier AI title, never the owner's; the check
/// sits in the write because the owner may rename while the model answers.
/// Leaves `updated_at` (list order) alone. True when the title changed hands.
pub fn apply_ai_title(c: &Connection, thread_id: &str, title: &str, force: bool) -> AppResult<bool> {
    let n = c.execute(
        "UPDATE agents_threads SET title = ?2, title_source = ?3 WHERE id = ?1 AND (?4 OR title_source != ?5)",
        params![thread_id, title, SOURCE_AI, force, SOURCE_USER],
    )?;
    Ok(n > 0)
}

/// Generate and save a title. `None` when there is nothing to do, the guard
/// is pausing after a failure, or the answer was empty; errors leave the
/// existing title.
async fn generate(app: &AppHandle, db: &Db, thread_id: String, run_id: Option<i64>, force: bool) -> AppResult<Option<String>> {
    let _guard = llm_guard::one_at_a_time("agents.thread_title").await;
    let tid = thread_id.clone();
    let Some((prompt, result)) = db.call(move |c| title_inputs(c, &tid, run_id, force)).await? else {
        return Ok(None);
    };
    let opts = LlmOptions { max_tokens: 60, ..Default::default() };
    let key = format!("agents.title:{thread_id}");
    let Some(title) = llm_guard::complete(&key, force, SYSTEM, &facts(&prompt, result.as_deref()), &opts, clean).await? else {
        return Ok(None);
    };
    let (tid, t) = (thread_id.clone(), title.clone());
    if db.call(move |c| apply_ai_title(c, &tid, &t, force)).await? {
        lifecycle::touched(app, db, &thread_id).await;
        Ok(Some(title))
    } else {
        Ok(None)
    }
}

/// A run finished: if it was the thread's first and the title still comes
/// from the prompt, name the thread in the background.
pub fn after_run(app: &AppHandle, db: &Db, thread_id: &str, run_id: i64) {
    let (app, db, thread_id) = (app.clone(), db.clone(), thread_id.to_string());
    tauri::async_runtime::spawn(async move {
        if let Err(e) = generate(&app, &db, thread_id.clone(), Some(run_id), false).await {
            log::warn!("agents: could not title thread {thread_id}: {e}");
        }
    });
}

/// "Regenerate title": ask the model for a new title now, replacing whatever
/// the thread has (the owner's own title included).
#[tauri::command]
#[specta::specta]
pub async fn agents_thread_regenerate_title(state: State<'_, AppState>, agents: State<'_, AgentsState>, thread_id: String) -> AppResult<Thread> {
    let tid = thread_id.clone();
    let named = generate(&agents.app, &state.db, thread_id, None, true).await?;
    if named.is_none() {
        return Err(AppError::External("the model didn't suggest a title; the old one stays".into()));
    }
    state.db.call(move |c| store::get_thread(c, &tid)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::agents::state::RunState;
    use crate::modules::agents::testkit;

    #[test]
    fn renames_are_trimmed_and_bounded() {
        assert_eq!(check_rename("  Fix the login bug \n").unwrap(), "Fix the login bug");
        assert!(matches!(check_rename("   "), Err(AppError::Invalid(_))));
        assert!(check_rename(&"é".repeat(MAX_TITLE_CHARS)).is_ok(), "the cap counts characters, not bytes");
        assert!(matches!(check_rename(&"x".repeat(MAX_TITLE_CHARS + 1)), Err(AppError::Invalid(_))));
    }

    #[test]
    fn model_answers_are_cut_down_to_a_title() {
        assert_eq!(clean("\n  \"Fix login redirect loop.\"\nmore"), "Fix login redirect loop");
        assert_eq!(clean("Title: Add dark mode toggle"), "Add dark mode toggle");
        assert_eq!(clean("**“Smart quotes here”**"), "Smart quotes here");
        assert_eq!(clean("One two three four five six seven eight"), "One two three four five six");
        assert_eq!(clean("Fix a, b, c, d, e, f, g"), "Fix a, b, c, d, e", "a word cap that ends on a comma drops it");
        assert_eq!(clean("Why does the build fail?"), "Why does the build fail");
        assert!(clean(&"x".repeat(200)).chars().count() <= 60);
        let long = clean("Investigate intermittently failing authentication middleware integration regression");
        assert!(long.chars().count() <= 60 && !long.ends_with(' '));
        assert_eq!(clean(""), "");
        assert_eq!(clean("  ...  "), "");
    }

    #[test]
    fn an_ai_title_never_replaces_the_owners_unless_forced() {
        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo_and_thread(c)?;
            c.execute("UPDATE agents_threads SET updated_at = 'then' WHERE id = 't1'", [])?;
            assert!(apply_ai_title(c, "t1", "Model title", false)?);
            let t = store::get_thread(c, "t1")?;
            assert_eq!((t.title.as_str(), t.title_source.as_str(), t.updated_at.as_str()), ("Model title", SOURCE_AI, "then"));
            assert!(apply_ai_title(c, "t1", "Second try", false)?, "an AI title may be replaced by another");

            c.execute("UPDATE agents_threads SET title = 'Mine', title_source = 'user' WHERE id = 't1'", [])?;
            assert!(!apply_ai_title(c, "t1", "Model title", false)?);
            assert_eq!(store::get_thread(c, "t1")?.title, "Mine");
            assert!(apply_ai_title(c, "t1", "Regenerated", true)?, "Regenerate title replaces even the owner's");
            let t = store::get_thread(c, "t1")?;
            assert_eq!((t.title.as_str(), t.title_source.as_str()), ("Regenerated", SOURCE_AI));
            assert!(!apply_ai_title(c, "nope", "x", true)?);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn only_the_first_run_of_a_prompt_titled_thread_asks_for_a_title() {
        let db = crate::modules::test_db();
        db.with(|c| {
            testkit::repo_and_thread(c)?;
            assert_eq!(title_inputs(c, "t1", None, true)?, None, "no runs yet");
            let first = lifecycle::queue_run(c, "t1", "Fix the login page")?.run_id;
            for s in [RunState::Starting, RunState::Working, RunState::Done] {
                lifecycle::transition_sync(c, first, s, None)?;
            }
            c.execute("UPDATE agents_runs SET result_text = 'Fixed it' WHERE id = ?1", [first])?;
            let second = lifecycle::queue_run(c, "t1", "Also the signup page")?.run_id;

            assert_eq!(title_inputs(c, "t1", Some(first), false)?, Some(("Fix the login page".to_string(), Some("Fixed it".to_string()))));
            assert_eq!(title_inputs(c, "t1", Some(second), false)?, None, "a follow-up never retitles");
            c.execute("UPDATE agents_threads SET title_source = 'user' WHERE id = 't1'", [])?;
            assert_eq!(title_inputs(c, "t1", Some(first), false)?, None, "the owner renamed it");
            assert!(title_inputs(c, "t1", None, true)?.is_some(), "Regenerate title still works");
            assert!(matches!(title_inputs(c, "nope", None, true), Err(AppError::NotFound(_))));
            Ok(())
        })
        .unwrap();
    }
}
