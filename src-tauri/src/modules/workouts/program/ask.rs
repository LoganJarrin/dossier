//! Plain-words routine edits: the model gets the routine as text and the
//! owner's request, and answers with the whole revised text. That text goes
//! through the same preview as a hand edit and is never applied here; the
//! owner reviews and saves it in the text editor.

use serde::Serialize;

use super::routine::Preview;
use super::text::MAX_DAYS;
use crate::core::error::{AppError, AppResult};
use crate::modules::workouts::names::MUSCLES;

/// In characters.
pub const MAX_REQUEST: usize = 1_000;

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AskResult {
    /// The model's revised routine, cleaned, for the text editor.
    pub text: String,
    /// The program the request was made against; pass it to `apply_text`.
    pub base_version_id: String,
    pub preview: Preview,
}

/// The trimmed request, or why it can't be sent.
pub fn check_request(request: &str) -> AppResult<String> {
    let r = request.trim();
    if r.is_empty() {
        return Err(AppError::invalid("Say what to change in the routine first"));
    }
    if r.chars().count() > MAX_REQUEST {
        return Err(AppError::invalid(format!("Keep the request to {MAX_REQUEST} characters")));
    }
    Ok(r.to_string())
}

const INTRO: &str = "You edit a gym training routine written in a plain-text format, following the owner's request.";

const FORMAT: &str = "The format:
- Each day starts with a heading line: `## Mon: Title — tag`. The weekday is one of Sun, Mon, Tue, Wed, Thu, Fri, Sat. The ` — tag` part is optional.
- Each exercise is one line under its day: `Name 4x8-10 [bw+] (muscle) | variants: Alternative one, Alternative two — note`.
- `4x8-10` is sets, a lowercase x, then reps or a rep range (low-high). Write it in plain ASCII: x and a hyphen, never × or an en dash.
- `[bw]` marks a bodyweight lift and `[bw+]` bodyweight plus added load. A line without either tag is a weighted lift.
- `(muscle)` is the main muscle worked, one from the allowed list below.
- `| variants: a, b` lists alternative exercises, separated by commas. Optional.
- ` — note` (an em dash) starts a note, which always comes last on the line. Optional.
- A blank line separates days.";

const RULES: &str = "Rules:
- Change only what the request asks for. Copy every other line exactly as it is, byte for byte, in the same order.
- Write every exercise line in full: sets and reps, its [bw] or [bw+] tag if it has one, and its muscle. A line without sets and reps or without its tag changes the lift.
- To replace an exercise with another, rewrite that line in place so it keeps its position. Put a new exercise on a new line where it belongs.
- If the request is unclear or can't be done within the format and limits, return the routine unchanged.
- Output only the complete revised routine in this format: no explanation, no code fences, no headings or comments of your own.";

/// The system prompt: the format, the allowed muscles, the limits and the
/// rules. The same for every request, so the API caches it.
pub fn system() -> String {
    format!(
        "{INTRO}\n\n{FORMAT}\n\nAllowed muscles, written exactly like this inside the parentheses: {}.\n\n\
         Limits: at most {MAX_DAYS} days, each on a different weekday. Sets from 1 to 20. Reps from 0 to 100, low end first. \
         Exercise names up to 120 characters, day titles and tags up to 80, notes up to 300. At most 10 variants of up to 80 characters each.\n\n{RULES}",
        MUSCLES.join(", ")
    )
}

/// The user message: the current routine and the owner's request.
pub fn build_prompt(current: &str, request: &str) -> String {
    format!(
        "The current routine:\n<routine>\n{}\n</routine>\n\nThe owner's request:\n<request>\n{}\n</request>\n\n\
         Reply with the full revised routine only.",
        current.trim_end(),
        request.trim()
    )
}

/// What is inside the first ``` fence (less its language tag), up to the
/// closing fence or the end.
fn inside_fence(t: &str) -> Option<&str> {
    let open = t.find("```")?;
    let after = &t[open + 3..];
    let body = &after[after.find('\n').map_or(after.len(), |i| i + 1)..];
    Some(body.find("```").map_or(body, |end| &body[..end]))
}

fn inside_tag<'a>(t: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let rest = &t[t.find(&open)? + open.len()..];
    Some(rest.find(&format!("</{tag}>")).map_or(rest, |end| &rest[..end]))
}

/// The routine text out of the model's answer: inside a code fence or the
/// `<routine>` tags if it used them, from the first `##` heading on, with
/// one trailing newline like `to_text`. Text with no heading is kept, so the
/// preview reports it as line errors.
pub fn clean(answer: &str) -> String {
    let owned = answer.replace("\r\n", "\n");
    let t = inside_fence(&owned).unwrap_or(owned.as_str());
    let t = inside_tag(t, "routine").unwrap_or(t);
    let lines: Vec<&str> = t.lines().collect();
    let start = lines.iter().position(|l| l.trim_start().starts_with("##")).unwrap_or(0);
    let body = lines[start..].join("\n");
    let body = body.trim();
    if body.is_empty() {
        String::new()
    } else {
        format!("{body}\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::workouts::program::current_builtin;
    use crate::modules::workouts::program::text::{parse, to_text};

    fn routine() -> String {
        to_text(&current_builtin())
    }

    #[test]
    fn a_plain_answer_is_unchanged() {
        let r = routine();
        assert_eq!(clean(&r), r);
        assert_eq!(clean(&format!("\n\n{r}\n\n")), r);
    }

    #[test]
    fn fences_tags_and_prose_are_stripped() {
        let r = routine();
        assert_eq!(clean(&format!("```text\n{r}```")), r);
        assert_eq!(clean(&format!("Here is the revised routine:\n\n```\n{r}```\nLet me know!")), r);
        assert_eq!(clean(&format!("```\n{r}")), r, "an unclosed fence");
        assert_eq!(clean(&format!("<routine>\n{r}</routine>")), r);
        assert_eq!(clean(&format!("Sure, here it is.\n{r}")), r);
        assert_eq!(clean(&r.replace('\n', "\r\n")), r);
        assert!(parse(&clean(&format!("```\n{r}```"))).is_ok());
    }

    #[test]
    fn an_answer_without_a_routine_reaches_the_preview_as_is() {
        assert_eq!(clean("  \n```\n```\n"), "");
        assert_eq!(clean("I can't do that."), "I can't do that.\n");
        assert!(parse(&clean("I can't do that.")).is_err());
    }

    #[test]
    fn the_system_prompt_has_the_format_muscles_limits_and_rules() {
        let s = system();
        for m in MUSCLES {
            assert!(s.contains(*m), "{m}");
        }
        assert!(s.contains(&MUSCLES.join(", ")));
        for needle in ["## Mon: Title", "[bw+]", "| variants:", "at most 7 days", "Sets from 1 to 20", "byte for byte", "Output only"] {
            assert!(s.contains(needle), "{needle}");
        }
    }

    #[test]
    fn the_prompt_carries_the_routine_and_request_verbatim() {
        let r = routine();
        let p = build_prompt(&r, "  swap bench for incline DB press  ");
        assert!(p.contains(&format!("<routine>\n{}\n</routine>", r.trim_end())));
        assert!(p.contains("<request>\nswap bench for incline DB press\n</request>"));
    }

    #[test]
    fn requests_are_trimmed_and_capped_in_characters() {
        assert!(check_request("").is_err());
        assert!(check_request(" \n\t ").is_err());
        assert_eq!(check_request("  add face pulls to Pull ").unwrap(), "add face pulls to Pull");
        assert!(check_request(&"é".repeat(MAX_REQUEST)).is_ok());
        assert!(check_request(&"é".repeat(MAX_REQUEST + 1)).is_err());
    }
}
