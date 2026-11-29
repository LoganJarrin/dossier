//! What the first run after a rewind tells Claude. That run starts a fresh
//! session (rewind.rs), so its prompt opens with a note: what the rewind did
//! to the files, and the earlier runs' messages and final replies, capped to
//! about 4 KB with the newest runs kept. The note goes to the CLI only; the
//! stored prompt stays the owner's message.

use rusqlite::{params, Connection, OptionalExtension};

use crate::core::error::AppResult;
use crate::core::text::truncate_chars;

use super::compose::{plural, Fence};

const FENCE: Fence = Fence::new("EARLIER_RUNS");
/// Characters of each earlier prompt and reply kept.
const PROMPT_CHARS: usize = 500;
const REPLY_CHARS: usize = 700;
/// Characters of all the earlier runs together.
const BODY_CHARS: usize = 3_400;

/// The note for this launch, while the session the rewind asked for has
/// not started yet. The session begins at the newest `/clear` run up to
/// this one; it follows a rewind when the run before it was rewound. Keyed
/// on that run, so a later run still gets the note if the first one died
/// before the CLI started its session.
pub fn launch_note(c: &Connection, run_id: i64, session_started: bool) -> AppResult<Option<String>> {
    if session_started {
        return Ok(None);
    }
    let Some(thread_id) = c.query_row("SELECT thread_id FROM agents_runs WHERE id = ?1", [run_id], |r| r.get::<_, String>(0)).optional()? else {
        return Ok(None);
    };
    let boundary: Option<i64> = c.query_row(
        "SELECT MAX(id) FROM agents_runs WHERE thread_id = ?1 AND id <= ?2 AND new_session = 1",
        params![thread_id, run_id],
        |r| r.get(0),
    )?;
    let Some(boundary) = boundary else { return Ok(None) };
    let previous_rewound: bool = c
        .query_row(
            "SELECT rewound_at IS NOT NULL FROM agents_runs WHERE thread_id = ?1 AND id < ?2 ORDER BY id DESC LIMIT 1",
            params![thread_id, boundary],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(false);
    if !previous_rewound {
        return Ok(None);
    }
    let rewind: Option<(i64, bool)> = c
        .query_row(
            "SELECT run_id, files FROM agents_rewinds WHERE thread_id = ?1 AND undone_at IS NULL AND last_run_id < ?2 ORDER BY id DESC LIMIT 1",
            params![thread_id, boundary],
            |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0)),
        )
        .optional()?;
    let Some((before, files)) = rewind else { return Ok(None) };
    Ok(Some(note(&earlier_runs(c, &thread_id, before)?, files)))
}

/// The thread's runs before `before_run_id` that weren't rewound, oldest
/// first: (owner's message, final reply).
pub fn earlier_runs(c: &Connection, thread_id: &str, before_run_id: i64) -> AppResult<Vec<(String, Option<String>)>> {
    let mut st = c.prepare("SELECT prompt, result_text FROM agents_runs WHERE thread_id = ?1 AND id < ?2 AND rewound_at IS NULL ORDER BY id")?;
    let rows = st.query_map(params![thread_id, before_run_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)))?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

fn entry(prompt: &str, reply: Option<&str>) -> String {
    let reply = reply.map(str::trim).filter(|s| !s.is_empty()).map(|s| truncate_chars(s, REPLY_CHARS)).unwrap_or_else(|| "(no final reply)".into());
    format!("Owner: {}\nYou: {reply}", truncate_chars(prompt.trim(), PROMPT_CHARS))
}

pub fn note(runs: &[(String, Option<String>)], files: bool) -> String {
    let files_line = if files {
        "The worktree's files were put back to how they were before that run, and commits made since were undone."
    } else {
        "The worktree's files were not changed: they still hold the work of the rewound runs."
    };
    let head = format!("Dossier note: the owner rewound this thread to before one of its runs, so this message starts a fresh Claude session. {files_line}");
    if runs.is_empty() {
        return format!("{head} There were no earlier runs.");
    }
    let mut kept: Vec<String> = Vec::new();
    let mut used = 0;
    for (prompt, reply) in runs.iter().rev() {
        let e = entry(prompt, reply.as_deref());
        let len = e.chars().count() + 2;
        if !kept.is_empty() && used + len > BODY_CHARS {
            break;
        }
        used += len;
        kept.push(e);
    }
    let left_out = runs.len() - kept.len();
    kept.reverse();
    let mut body = kept.join("\n\n");
    if left_out > 0 {
        body = format!("({} left out)\n\n{body}", plural(left_out, "older run", "older runs"));
    }
    format!(
        "{head} The conversation before that point, each earlier run's message and your final reply:\n{}\n{}",
        FENCE.note("this thread's earlier conversation", "what was already discussed and done"),
        FENCE.wrap(&body)
    )
}

/// The prompt sent to the CLI: the note, then the owner's message.
pub fn prepend(note: &str, prompt: &str) -> String {
    format!("{note}\n\nThe owner's new message:\n\n{prompt}")
}
