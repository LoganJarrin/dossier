//! Applying a parsed tutor session: SAT counts and misses, the Albert flag,
//! this week's Physics sheet, the daily-note journal entry, retry to-dos on
//! their days, and the history row. `preview` reads only; `apply` writes all
//! of it in one transaction.

use chrono::NaiveDate;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::plan::sat;
use super::tutor_parse::{self, split_top_level, Miss, TutorLog};
use super::tutor_retry::Retry;
use super::vocab::SatSection;
use super::write::{self, SatErrorIn};
use super::{practice, store};
use crate::core::day;
use crate::core::error::{AppError, AppResult};
use crate::modules::notes::append;

pub const MAX_TEXT_CHARS: usize = 20_000;
pub const ALREADY_LOGGED: &str = "This session is already logged";

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub log: TutorLog,
    /// The label typed in the dialog, or the parser's guess.
    pub subject: String,
    /// What was (or will be) written, one plain sentence each.
    pub summary: Vec<String>,
    /// Parser warnings plus anything the database check turned up.
    pub warnings: Vec<String>,
    pub already_logged: bool,
    pub applied: bool,
    pub session_id: Option<i64>,
}

/// The `parsed_json` column: what was parsed and the sentences shown at the
/// time. Written by [`apply`]; [`StoredSummary`] reads the same fields back.
#[derive(Serialize)]
struct Stored<'a> {
    log: &'a TutorLog,
    summary: &'a [String],
}

/// The parts of a [`Stored`] row the history list shows. Missing or unreadable
/// fields read as empty, so an old row never fails the list.
#[derive(Deserialize, Default)]
#[serde(default)]
struct StoredSummary {
    summary: Vec<String>,
    log: StoredRetries,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct StoredRetries {
    retries: Vec<serde::de::IgnoredAny>,
}

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TutorSession {
    pub id: i64,
    pub day: String,
    pub subject: String,
    pub created_at: String,
    pub raw: String,
    /// The sentences shown when it was logged.
    pub summary: Vec<String>,
    pub retry_count: usize,
}

struct Albert {
    id: i64,
    unit: String,
}

struct Sheet {
    week: String,
    done: bool,
    topics: String,
}

/// Everything `apply` will write, worked out against the current database.
struct Plan {
    albert: Option<Albert>,
    sheet: Option<Sheet>,
    heading: String,
    summary: Vec<String>,
    warnings: Vec<String>,
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn short_day(day: &str) -> String {
    day::parse(day).map(|d| d.format("%a %-d %b").to_string()).unwrap_or_else(|| day.to_string())
}

fn sat_sentence(math: u32, rw: u32) -> Option<String> {
    let m = (math > 0).then(|| plural(math as usize, "SAT math question", "SAT math questions"));
    let r = (rw > 0).then(|| {
        let (one, many) = if math > 0 {
            ("reading and writing question", "reading and writing questions")
        } else {
            ("SAT reading and writing question", "SAT reading and writing questions")
        };
        plural(rw as usize, one, many)
    });
    match (m, r) {
        (Some(m), Some(r)) => Some(format!("Adds {m} and {r}.")),
        (Some(x), None) | (None, Some(x)) => Some(format!("Adds {x}.")),
        (None, None) => None,
    }
}

fn misses_sentence(misses: &[Miss]) -> Option<String> {
    if misses.is_empty() {
        return None;
    }
    let list: Vec<String> = misses.iter().map(|m| format!("{} · {}", m.domain, m.cause)).collect();
    Some(format!("Logs {}: {}.", plural(misses.len(), "missed question", "missed questions"), list.join(", ")))
}

fn find_albert(c: &Connection, unit: u8) -> AppResult<Option<Albert>> {
    let exact = format!("Unit {unit}");
    let prefix = format!("Unit {unit} %");
    Ok(c.query_row(
        "SELECT id, unit FROM study_albert_sets WHERE unit = ?1 OR unit LIKE ?2 ORDER BY ord, id LIMIT 1",
        params![exact, prefix],
        |r| Ok(Albert { id: r.get(0)?, unit: r.get(1)? }),
    )
    .optional()?)
}

fn plan_albert(c: &Connection, log: &TutorLog, plan: &mut Plan) -> AppResult<()> {
    let Some(p) = &log.precalc else { return Ok(()) };
    let (Some(unit), Some(sets)) = (p.unit, p.albert_sets) else { return Ok(()) };
    if sets == 0 {
        return Ok(());
    }
    match find_albert(c, unit)? {
        Some(a) => {
            plan.summary.push(format!("Marks the Albert sets for {} as done.", a.unit));
            plan.albert = Some(a);
        }
        None => plan.warnings.push(format!("No Albert unit matches Unit {unit}, so no sets were marked.")),
    }
    Ok(())
}

fn plan_sheet(c: &Connection, day: NaiveDate, log: &TutorLog, plan: &mut Plan) -> AppResult<()> {
    let Some(p) = &log.physics else { return Ok(()) };
    let week = day::iso_week_key(day);
    let current = practice::sheet(c, &week)?;
    let was_done = current.done;
    let mut topics = split_top_level(&current.miss_topics, &[',', ';']);
    let before = topics.len();
    for t in &p.missed_topics {
        if !topics.iter().any(|x| x.to_lowercase() == t.to_lowercase()) {
            topics.push(t.clone());
        }
    }
    let added = topics.len() - before;
    let mark = p.sheet_done == Some(true);
    let who = super::vocab::sheet_course().map_or("Weekly", |c| c.short());
    let done_part = match p.sheet_done {
        Some(true) if was_done => "already done",
        Some(true) => "marked done",
        Some(false) => "not done",
        None => "unchanged",
    };
    let topic_part = match (added, p.missed_topics.is_empty()) {
        (0, true) => None,
        (0, false) => Some("its missed topics are already listed".to_string()),
        (n, _) => Some(format!("adds {}", plural(n, "missed topic", "missed topics"))),
    };
    if !mark && topic_part.is_none() {
        if p.sheet_done == Some(false) {
            plan.summary.push(format!("{who} sheet for this week: not done, so nothing changes."));
        }
        return Ok(());
    }
    let sentence = match topic_part {
        Some(t) => format!("{who} sheet for this week: {done_part}; {t}."),
        None => format!("{who} sheet for this week: {done_part}."),
    };
    plan.summary.push(sentence);
    if mark || added > 0 {
        plan.sheet = Some(Sheet { week, done: was_done || mark, topics: topics.join(", ") });
    }
    Ok(())
}

fn retry_line(r: &Retry) -> String {
    if r.text.is_empty() {
        format!("{} retry", r.subject)
    } else {
        format!("{} retry: {}", r.subject, r.text)
    }
}

fn plan(c: &Connection, day: NaiveDate, log: &TutorLog, subject: &str, time_hm: &str) -> AppResult<Plan> {
    let heading = format!("Tutor · {subject} ({time_hm})");
    let mut plan = Plan { albert: None, sheet: None, heading, summary: Vec::new(), warnings: Vec::new() };
    plan.summary.extend(sat_sentence(log.sat_math, log.sat_rw));
    plan.summary.extend(misses_sentence(&log.misses));
    plan_albert(c, log, &mut plan)?;
    plan_sheet(c, day, log, &mut plan)?;
    plan.summary.push(format!(
        "Adds a “{}” section with {} to the note for {}.",
        plan.heading,
        plural(log.lines.len(), "line", "lines"),
        short_day(&day::fmt(day))
    ));
    for r in &log.retries {
        plan.summary.push(format!("Reminders: {} — {}", short_day(&r.day), retry_line(r)));
    }
    Ok(plan)
}

fn already_logged(c: &Connection, day: &str, raw: &str) -> AppResult<bool> {
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM study_tutor_sessions WHERE day = ?1 AND raw = ?2)",
        params![day, raw],
        |r| r.get(0),
    )?)
}

fn outcome(log: TutorLog, subject: String, plan: Plan, already: bool, session_id: Option<i64>) -> Outcome {
    let mut warnings = log.warnings.clone();
    warnings.extend(plan.warnings);
    if already {
        warnings.push(format!("{ALREADY_LOGGED} for this day."));
    }
    Outcome { log, subject, summary: plan.summary, warnings, already_logged: already, applied: session_id.is_some(), session_id }
}

fn subject_for(log: &TutorLog, label: Option<&str>) -> String {
    label.map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).unwrap_or_else(|| log.subject.clone())
}

/// What `apply` would write, without writing anything.
pub fn preview(c: &Connection, day: NaiveDate, raw: &str, label: Option<&str>, time_hm: &str) -> AppResult<Outcome> {
    let raw = raw.trim();
    let log = tutor_parse::parse(raw, day);
    let subject = subject_for(&log, label);
    let plan = plan(c, day, &log, &subject, time_hm)?;
    let already = already_logged(c, &day::fmt(day), raw)?;
    Ok(outcome(log, subject, plan, already, None))
}

fn journal_blocks(log: &TutorLog, heading: &str) -> Vec<Value> {
    let mut blocks = vec![append::heading(heading, 3)];
    for l in &log.lines {
        let text = if l.label.is_empty() { l.text.clone() } else { format!("{}: {}", l.label, l.text) };
        blocks.push(append::bullet(&text));
    }
    blocks
}

fn write_retries(c: &Connection, retries: &[Retry]) -> AppResult<()> {
    let mut days: Vec<&str> = Vec::new();
    for r in retries {
        if !days.contains(&r.day.as_str()) {
            days.push(&r.day);
        }
    }
    for day in days {
        let items: Vec<Value> =
            retries.iter().filter(|r| r.day == day).map(|r| append::check_item(&retry_line(r), false)).collect();
        append::append_to_daily(c, day, &items)?;
    }
    Ok(())
}

/// Write the whole session in one transaction, refusing a repeat of the same text.
pub fn apply(c: &mut Connection, day: NaiveDate, raw: &str, label: Option<&str>, time_hm: &str) -> AppResult<Outcome> {
    let raw = raw.trim();
    let day_s = day::fmt(day);
    let log = tutor_parse::parse(raw, day);
    let subject = subject_for(&log, label);
    let tx = c.transaction()?;
    if already_logged(&tx, &day_s, raw)? {
        return Err(AppError::Conflict(ALREADY_LOGGED.into()));
    }
    let plan = plan(&tx, day, &log, &subject, time_hm)?;
    for (section, n) in [(SatSection::Math, log.sat_math), (SatSection::Rw, log.sat_rw)] {
        if n > 0 {
            sat::bump_on(&tx, &day_s, section, i64::from(n))?;
        }
    }
    for m in &log.misses {
        let miss = SatErrorIn { day: &day_s, domain: &m.domain, cause: &m.cause, note: &m.note, resolved: false };
        write::add_sat_error(&tx, &miss)?;
    }
    if let Some(a) = &plan.albert {
        write::set_albert_flags(&tx, a.id, None, Some(true))?;
    }
    if let Some(s) = &plan.sheet {
        write::set_sheet(&tx, &s.week, s.done, &s.topics)?;
    }
    append::append_to_daily(&tx, &day_s, &journal_blocks(&log, &plan.heading))?;
    write_retries(&tx, &log.retries)?;
    let stored = Stored { log: &log, summary: &plan.summary };
    tx.execute(
        "INSERT INTO study_tutor_sessions(day, subject, raw, parsed_json) VALUES (?1, ?2, ?3, ?4)",
        params![day_s, subject, raw, serde_json::to_string(&stored)?],
    )?;
    let id = tx.last_insert_rowid();
    tx.commit()?;
    Ok(outcome(log, subject, plan, false, Some(id)))
}

/// The day's logged sessions that were not deleted, oldest first.
pub fn sessions_on(c: &Connection, day: &str) -> AppResult<Vec<TutorSession>> {
    store::rows(
        c,
        "SELECT id, day, subject, created_at, raw, parsed_json FROM study_tutor_sessions
         WHERE day = ?1 AND hidden = 0 ORDER BY created_at, id",
        [day],
        |r| {
            let parsed: String = r.get(5)?;
            let stored: StoredSummary = serde_json::from_str(&parsed).unwrap_or_default();
            Ok(TutorSession {
                id: r.get(0)?,
                day: r.get(1)?,
                subject: r.get(2)?,
                created_at: r.get(3)?,
                raw: r.get(4)?,
                retry_count: stored.log.retries.len(),
                summary: stored.summary,
            })
        },
    )
}

/// Hides the history row; counts, misses, the sheet and notes stay, and so
/// does the record that this text was applied, so pasting it again can't
/// count everything twice.
pub fn hide_session(c: &Connection, id: i64) -> AppResult<()> {
    store::touched(c.execute("UPDATE study_tutor_sessions SET hidden = 1 WHERE id = ?1 AND hidden = 0", [id])?, "that tutor session")
}

#[cfg(test)]
#[path = "tutor_log_tests.rs"]
mod tests;
