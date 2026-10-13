//! Tutor-session commands: preview or log a pasted summary block, list the
//! day's logged sessions, and delete a history row.

use tauri::State;

use super::guards;
use super::tutor_log::{self, Outcome, TutorSession, MAX_TEXT_CHARS};
use crate::core::day;
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;

const MAX_LABEL_CHARS: usize = 60;

/// Trimmed, non-empty and at most [`MAX_TEXT_CHARS`] characters.
pub fn check_text(text: &str) -> AppResult<String> {
    let t = text.trim();
    if t.is_empty() {
        return Err(AppError::invalid("Paste the summary block from your tutor session first."));
    }
    if t.chars().count() > MAX_TEXT_CHARS {
        return Err(AppError::invalid(
            "That is longer than 20,000 characters; paste just the summary block from the end of the session.",
        ));
    }
    Ok(t.to_string())
}

/// One line, at most 60 characters; blank means "use the guess".
pub fn check_label(label: Option<String>) -> Option<String> {
    let one_line = label?.replace(['\n', '\r', '\t'], " ");
    Some(guards::clean_text(&one_line, MAX_LABEL_CHARS)).filter(|l| !l.is_empty())
}

fn local_time_hm() -> String {
    chrono::Local::now().format("%-I:%M %p").to_string()
}

#[tauri::command]
#[specta::specta]
pub async fn study_tutor_log(
    state: State<'_, AppState>,
    day: String,
    text: String,
    subject_label: Option<String>,
    apply: bool,
) -> AppResult<Outcome> {
    let day = guards::day(&day, "day")?;
    let text = check_text(&text)?;
    let label = check_label(subject_label);
    let time = local_time_hm();
    state
        .db
        .call(move |c| {
            if apply {
                tutor_log::apply(c, day, &text, label.as_deref(), &time)
            } else {
                tutor_log::preview(c, day, &text, label.as_deref(), &time)
            }
        })
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn study_tutor_sessions_list(state: State<'_, AppState>, day: String) -> AppResult<Vec<TutorSession>> {
    let day = day::fmt(guards::day(&day, "day")?);
    state.db.call(move |c| tutor_log::sessions_on(c, &day)).await
}

/// Hides the history row; what the session wrote stays (see `tutor_log::hide_session`).
#[tauri::command]
#[specta::specta]
pub async fn study_tutor_session_delete(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    state.db.call(move |c| tutor_log::hide_session(c, id)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_and_label_guards() {
        assert!(check_text("   ").is_err());
        assert!(check_text(&"a".repeat(MAX_TEXT_CHARS + 1)).is_err());
        assert_eq!(check_text("  SAT: math 1 ").unwrap(), "SAT: math 1");
        assert_eq!(check_label(Some("  Physics\nreview ".into())), Some("Physics review".into()));
        assert_eq!(check_label(Some("   ".into())), None);
        assert_eq!(check_label(None), None);
        assert_eq!(check_label(Some("x".repeat(80))).map(|l| l.chars().count()), Some(60));
    }
}
