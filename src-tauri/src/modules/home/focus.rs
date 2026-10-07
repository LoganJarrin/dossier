//! The optional one-sentence "focus for today", written by `core::llm` from
//! the brief's facts. Off by default, cached per day in the core settings
//! table, and fetched separately so it never blocks the brief.

use chrono::{DateTime, Local};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::brief::Brief;
use crate::core::error::AppResult;

pub const CACHE_KEY: &str = "home.focus";
pub const MAX_CHARS: usize = 220;

pub const SYSTEM: &str = "You suggest one focus for the reader's day, based only on the facts given. \
Write a single calm, practical sentence of at most 25 words. No greeting, no emoji, no lists, no \
quotes. Never scold or mention guilt about missed study, school or training.";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FocusLine {
    pub day: String,
    pub text: String,
}

pub fn cached(c: &Connection, day: &str) -> AppResult<Option<FocusLine>> {
    Ok(crate::core::settings::get::<FocusLine>(c, CACHE_KEY)
        .filter(|f| f.day == day && !f.text.is_empty()))
}

pub fn store(c: &Connection, line: &FocusLine) -> AppResult<()> {
    crate::core::settings::put(c, CACHE_KEY, line)
}

fn local_time(instant: &str) -> String {
    DateTime::parse_from_rfc3339(instant)
        .map(|d| d.with_timezone(&Local).format("%-I:%M %p").to_string())
        .unwrap_or_default()
}

/// The facts the model sees: titles, counts and times only. No email
/// addresses, senders or mail text leave the machine for this.
pub fn facts(b: &Brief, weekday: &str) -> String {
    let mut out = vec![format!("Today is {weekday}, {}.", b.day)];
    if let Some(cal) = b.calendar.as_ref().and_then(|s| s.data.as_ref()) {
        for e in &cal.all_day {
            out.push(format!("All day: {}", e.title));
        }
        for e in &cal.events {
            out.push(format!("Event {}–{}: {}", local_time(&e.start_at), local_time(&e.end_at), e.title));
        }
    }
    if let Some(s) = b.study.as_ref().and_then(|s| s.data.as_ref()) {
        if s.total > 0 {
            out.push(format!("Study plan ({}): {} of {} blocks done.", s.label, s.done, s.total));
        }
        if s.missed_school {
            out.push("Not at school today.".into());
        }
        if let Some(t) = &s.next_test {
            out.push(format!("Next test: {} ({}) in {} days.", t.title, t.course, t.in_days));
        }
    }
    if let Some(t) = b.training.as_ref().and_then(|s| s.data.as_ref()) {
        if t.rest || t.vacation {
            out.push("Training: rest day.".into());
        } else {
            out.push(format!("Training: {}, {} of {} sets logged.", t.title, t.sets_done, t.sets_total));
        }
        out.push(format!("Protein so far {:.0} g of {:.0} g.", t.protein, t.protein_target));
    }
    if let Some(a) = b.agents.as_ref().and_then(|s| s.data.as_ref()) {
        out.push(format!(
            "Coding agents: {} waiting on the reader, {} finished runs to review, {} running.",
            a.needs_you_count, a.review_count, a.running
        ));
    }
    if let Some(m) = b.mail.as_ref().and_then(|s| s.data.as_ref()) {
        out.push(format!("Email needing action: {}.", m.action_count));
    }
    out.join("\n")
}

/// First line of the model's answer, trimmed of quotes and capped.
pub fn clean(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    let line = line.trim_matches(|c: char| c == '"' || c == '“' || c == '”' || c == '\'');
    let capped: String = line.chars().take(MAX_CHARS).collect();
    capped.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_model_text() {
        assert_eq!(clean("\n  \"Ship the review queue first.\"\nextra"), "Ship the review queue first.");
        assert_eq!(clean("").len(), 0);
        assert_eq!(clean(&"x".repeat(500)).chars().count(), MAX_CHARS);
    }

    #[test]
    fn cache_is_per_day() {
        let db = crate::modules::test_db();
        db.with(|c| {
            let line = FocusLine { day: "2026-10-07".into(), text: "Do one thing.".into() };
            store(c, &line)?;
            assert_eq!(cached(c, "2026-10-07")?, Some(line));
            assert_eq!(cached(c, "2026-10-08")?, None);
            Ok(())
        })
        .unwrap();
    }
}
