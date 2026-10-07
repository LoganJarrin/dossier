//! The Daily Brief: one read-only snapshot of today across every module.
//! Each section is built independently; a missing source becomes a quiet
//! setup hint and a failing one an error line, so the brief always renders.

use chrono::NaiveDate;
use rusqlite::Connection;
use serde::Serialize;

use super::brief_sources as src;
use super::settings::{self, BriefSettings};
use crate::core::error::AppResult;
use crate::core::time::now_rfc3339;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum SectionStatus {
    /// Data (possibly empty) is available.
    Ready,
    /// The source is not connected yet; `hint` says how.
    Setup,
    /// Reading the source failed; `hint` carries the reason.
    Error,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Section<T> {
    pub status: SectionStatus,
    pub hint: Option<String>,
    pub data: Option<T>,
}

impl<T> Section<T> {
    pub fn ready(data: T) -> Self {
        Self { status: SectionStatus::Ready, hint: None, data: Some(data) }
    }
    pub fn ready_with_hint(data: Option<T>, hint: impl Into<String>) -> Self {
        Self { status: SectionStatus::Ready, hint: Some(hint.into()), data }
    }
    pub fn setup(hint: impl Into<String>) -> Self {
        Self { status: SectionStatus::Setup, hint: Some(hint.into()), data: None }
    }
    pub fn error(hint: impl Into<String>) -> Self {
        Self { status: SectionStatus::Error, hint: Some(hint.into()), data: None }
    }
}

// ---- section payloads ----

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BriefEvent {
    pub key: String,
    pub source: String,
    pub title: String,
    pub start_at: String,
    pub end_at: String,
    pub all_day: bool,
    pub location: Option<String>,
    pub meet_link: Option<String>,
    pub html_link: Option<String>,
    pub color: String,
    pub calendar_name: String,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CalendarBrief {
    pub all_day: Vec<BriefEvent>,
    /// Timed events overlapping today, by start. The frontend marks the
    /// current and next one against its own clock.
    pub events: Vec<BriefEvent>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StudyBlock {
    pub key: String,
    pub label: String,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StudyTest {
    pub title: String,
    pub course: String,
    pub day: String,
    pub in_days: i64,
    pub practiced: bool,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StudyBrief {
    pub label: String,
    pub blocks: Vec<StudyBlock>,
    pub done: usize,
    pub total: usize,
    /// "Missed school" was set for today. Shown neutrally, never as a failure.
    pub missed_school: bool,
    pub school_day: bool,
    pub no_school: bool,
    pub next_test: Option<StudyTest>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct HabitBrief {
    pub name: String,
    pub done: bool,
    pub skipped: bool,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TrainingBrief {
    pub title: String,
    pub tag: String,
    pub rest: bool,
    pub vacation: bool,
    pub sets_done: i64,
    pub sets_total: i64,
    pub protein: f64,
    pub protein_target: f64,
    pub habits: Vec<HabitBrief>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ThreadRef {
    pub thread_id: String,
    pub title: String,
    pub repo: String,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ReviewRef {
    pub run_id: i64,
    pub thread_id: String,
    pub title: String,
    pub state: crate::modules::agents::state::RunState,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentsBrief {
    pub needs_you: Vec<ThreadRef>,
    pub needs_you_count: i64,
    pub review: Vec<ReviewRef>,
    pub review_count: i64,
    pub running: i64,
    pub queued: i64,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MailLine {
    pub text: String,
    /// Account, thread and (for digests written since the in-app reader)
    /// message id, so the line opens in Dossier's reader.
    pub account: String,
    pub thread_id: String,
    pub message_id: Option<String>,
    pub link: String,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MailBrief {
    pub actions: Vec<MailLine>,
    pub action_count: usize,
    /// Messages the digest covered (Important + School only).
    pub message_count: usize,
    /// Undismissed unread mail in Important + School right now.
    pub unread_count: usize,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct NewsBrief {
    pub headline: String,
    pub summary: String,
    pub url: Option<String>,
    pub story_count: usize,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Brief {
    pub day: String,
    pub greeting: String,
    /// One plain line of today's facts ("3 events · Push A · 1 agent needs you").
    pub summary: String,
    pub generated_at: String,
    /// Visible section ids in the user's order. Hidden sections are `None`.
    pub order: Vec<String>,
    pub focus_enabled: bool,
    pub calendar: Option<Section<CalendarBrief>>,
    pub study: Option<Section<StudyBrief>>,
    pub training: Option<Section<TrainingBrief>>,
    pub agents: Option<Section<AgentsBrief>>,
    pub mail: Option<Section<MailBrief>>,
    pub news: Option<Section<NewsBrief>>,
}

/// What the command knows that SQLite does not.
#[derive(Debug, Clone, Copy)]
pub struct BriefInput {
    pub today: NaiveDate,
    /// Local hour, for the greeting.
    pub hour: u32,
}

pub fn greeting(hour: u32) -> &'static str {
    match hour {
        0..=4 => "Working late",
        5..=11 => "Good morning",
        12..=17 => "Good afternoon",
        _ => "Good evening",
    }
}

/// Turn a section result into a section, logging and surfacing failures.
pub(super) fn guarded<T>(what: &str, r: AppResult<Section<T>>) -> Section<T> {
    r.unwrap_or_else(|e| {
        log::warn!("home brief: {what} failed: {e}");
        Section::error(format!("Could not read {what}: {e}"))
    })
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The greeting's second line, from whatever sections have data.
pub fn summary_line(b: &Brief) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(cal) = b.calendar.as_ref().and_then(|s| s.data.as_ref()) {
        let n = cal.events.len() + cal.all_day.len();
        if n > 0 {
            parts.push(plural(n, "event", "events"));
        }
    }
    if let Some(st) = b.study.as_ref().and_then(|s| s.data.as_ref()) {
        if st.total > 0 {
            parts.push(format!("{}/{} study blocks", st.done, st.total));
        }
    }
    if let Some(t) = b.training.as_ref().and_then(|s| s.data.as_ref()) {
        parts.push(if t.rest || t.vacation { "Rest day".into() } else { t.title.clone() });
    }
    if let Some(a) = b.agents.as_ref().and_then(|s| s.data.as_ref()) {
        if a.needs_you_count > 0 {
            let n = a.needs_you_count as usize;
            parts.push(format!("{} need{} you", plural(n, "agent", "agents"), if n == 1 { "s" } else { "" }));
        }
        if a.review_count > 0 {
            parts.push(format!("{} to review", a.review_count));
        }
    }
    if parts.is_empty() {
        "A quiet day so far.".into()
    } else {
        parts.join(" · ")
    }
}

/// Build the brief for `input.today`, honouring the user's section settings.
pub fn assemble(c: &Connection, input: &BriefInput) -> AppResult<Brief> {
    let prefs: BriefSettings = settings::load(c)?;
    let day = input.today.format("%Y-%m-%d").to_string();
    let on = |id: &str| prefs.shows(id);

    let mut b = Brief {
        day: day.clone(),
        greeting: greeting(input.hour).into(),
        summary: String::new(),
        generated_at: now_rfc3339(),
        order: prefs.visible.iter().map(|s| s.to_string()).collect(),
        focus_enabled: prefs.focus,
        calendar: on("calendar").then(|| guarded("the calendar", src::calendar(c, input.today))),
        study: on("study").then(|| guarded("study", src::study(c, input.today))),
        training: on("training").then(|| guarded("training", src::training(c, &day))),
        agents: on("agents").then(|| guarded("agents", src::agents(c))),
        mail: on("mail").then(|| guarded("the mail digest", src::mail(c, &day))),
        news: on("news").then(|| guarded("the AI briefing", src::news(c, &day))),
    };
    b.summary = summary_line(&b);
    Ok(b)
}
