//! The Weekly Review: one read-only snapshot of a Monday–Sunday week across
//! every module, plus the reflection saved for that week. Like the brief, each
//! section is built independently and degrades to a setup hint or an error
//! line, so the page always renders.

use chrono::NaiveDate;
use rusqlite::Connection;
use serde::Serialize;

use super::brief::{guarded, Section};
use super::week_agents::{self, AgentsWeek};
use super::week_reflection::{self, Reflection};
use super::week_sources::{self, NextWeek, NotesWeek};
use crate::core::day::{fmt as day_key, WeekRange};
use crate::core::error::AppResult;
use crate::core::time::now_rfc3339;
use crate::modules::study::summary::{self as study_summary, WeekSummary as StudyWeek};
use crate::modules::workouts::view::summary::{self as training_summary, TrainingWeek};

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WeekReview {
    pub week_start: String,
    pub week_end: String,
    pub iso_week: String,
    pub prev_start: String,
    pub next_start: String,
    /// The week holds today.
    pub is_current: bool,
    /// The week starts after today.
    pub is_future: bool,
    pub generated_at: String,
    pub agents: Section<AgentsWeek>,
    pub training: Section<TrainingWeek>,
    pub study: Section<StudyWeek>,
    pub notes: Section<NotesWeek>,
    pub next_week: Section<NextWeek>,
    pub reflection: Reflection,
}

/// What the command knows that SQLite does not.
#[derive(Debug, Clone, Copy)]
pub struct WeekInput {
    pub range: WeekRange,
    pub today: NaiveDate,
}

fn study(c: &Connection, range: &WeekRange) -> AppResult<Section<StudyWeek>> {
    let data = study_summary::week(c, range)?;
    Ok(if data.calendar_known {
        Section::ready(data)
    } else {
        Section::ready_with_hint(Some(data), "Pick your school calendar in Settings so school days count correctly.")
    })
}

fn training(c: &Connection, range: &WeekRange, today: NaiveDate) -> AppResult<Section<TrainingWeek>> {
    Ok(match training_summary::week(c, range, today)? {
        Some(t) => Section::ready(t),
        None => Section::setup("Set up your Training program in Settings."),
    })
}

pub fn assemble(c: &Connection, input: &WeekInput) -> AppResult<WeekReview> {
    let r = input.range;
    Ok(WeekReview {
        week_start: day_key(r.monday),
        week_end: day_key(r.sunday),
        iso_week: r.iso_week(),
        prev_start: day_key(r.prev().monday),
        next_start: day_key(r.next().monday),
        is_current: r.contains(input.today),
        is_future: r.monday > input.today,
        generated_at: now_rfc3339(),
        agents: guarded("agents", week_agents::agents(c, &r)),
        training: guarded("training", training(c, &r, input.today)),
        study: guarded("study", study(c, &r)),
        notes: guarded("notes", week_sources::notes(c, &r)),
        next_week: guarded("next week", week_sources::next_week(c, &r)),
        reflection: week_reflection::load(c, &day_key(r.monday))?,
    })
}
