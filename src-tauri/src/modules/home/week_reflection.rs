//! The reflection saved per week (what went well, what slipped, one focus for
//! next week) and the optional neutral summary, cached on the same row in
//! `home_weekly_reviews`. The summary is written by `core::llm` from counts and
//! titles only: the reflection text never leaves the machine.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::week::WeekReview;
use crate::core::error::{AppError, AppResult};
use crate::core::time::now_rfc3339;

/// Longest answer accepted per prompt, in characters.
pub const MAX_FIELD_CHARS: usize = 2000;
/// Longest summary kept, in characters.
pub const MAX_SUMMARY_CHARS: usize = 700;

pub const SYSTEM: &str = "You write a short, neutral summary of the reader's past week from the facts given. \
Write two to four plain sentences, at most 80 words. State what happened; do not give advice, praise or \
judgement, and never scold about missed study, school or training. No greeting, no emoji, no lists, no headings.";

#[derive(Debug, Clone, Default, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Reflection {
    pub week_start: String,
    pub went_well: String,
    pub slipped: String,
    pub focus: String,
    pub summary: Option<String>,
    pub summary_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ReflectionInput {
    pub went_well: String,
    pub slipped: String,
    pub focus: String,
}

impl ReflectionInput {
    /// Trimmed copy, or an error naming the field that is too long.
    pub fn validated(&self) -> AppResult<Self> {
        let check = |label: &str, v: &str| -> AppResult<String> {
            let t = v.trim();
            if t.chars().count() > MAX_FIELD_CHARS {
                return Err(AppError::invalid(format!("\"{label}\" is limited to {MAX_FIELD_CHARS} characters.")));
            }
            Ok(t.to_string())
        };
        Ok(Self {
            went_well: check("What went well", &self.went_well)?,
            slipped: check("What slipped", &self.slipped)?,
            focus: check("One focus for next week", &self.focus)?,
        })
    }
}

/// The saved reflection for the week starting `week_start`, blank when none.
pub fn load(c: &Connection, week_start: &str) -> AppResult<Reflection> {
    let row = c
        .query_row(
            "SELECT went_well, slipped, focus, summary, summary_at, updated_at
             FROM home_weekly_reviews WHERE week_start = ?1",
            [week_start],
            |r| {
                Ok(Reflection {
                    week_start: week_start.to_string(),
                    went_well: r.get(0)?,
                    slipped: r.get(1)?,
                    focus: r.get(2)?,
                    summary: r.get(3)?,
                    summary_at: r.get(4)?,
                    updated_at: r.get(5)?,
                })
            },
        )
        .optional()?
        // A row holding only a cached summary is not a saved reflection.
        .map(|r| if r.went_well.is_empty() && r.slipped.is_empty() && r.focus.is_empty() { Reflection { updated_at: None, ..r } } else { r });
    Ok(row.unwrap_or_else(|| Reflection { week_start: week_start.to_string(), ..Reflection::default() }))
}

/// Save the three answers, keeping any cached summary.
pub fn save(c: &Connection, week_start: &str, input: &ReflectionInput) -> AppResult<Reflection> {
    let v = input.validated()?;
    c.execute(
        "INSERT INTO home_weekly_reviews(week_start, went_well, slipped, focus, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(week_start) DO UPDATE SET went_well = excluded.went_well, slipped = excluded.slipped,
           focus = excluded.focus, updated_at = excluded.updated_at",
        params![week_start, v.went_well, v.slipped, v.focus, now_rfc3339()],
    )?;
    load(c, week_start)
}

/// Whether a cached summary still stands. A finished week's summary is final;
/// the current week's is rewritten once a day as the week fills in.
pub fn summary_fresh(summary_at: Option<&str>, week_start: &str, today: chrono::NaiveDate) -> bool {
    let Ok(monday) = chrono::NaiveDate::parse_from_str(week_start, "%Y-%m-%d") else { return true };
    if today >= monday + chrono::Duration::days(7) {
        return true;
    }
    summary_at
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .is_some_and(|at| at.with_timezone(&chrono::Local).date_naive() >= today)
}

/// Cache a summary for the week, creating the row when needed.
pub fn store_summary(c: &Connection, week_start: &str, text: &str) -> AppResult<Reflection> {
    c.execute(
        "INSERT INTO home_weekly_reviews(week_start, summary, summary_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(week_start) DO UPDATE SET summary = excluded.summary, summary_at = excluded.summary_at",
        params![week_start, text, now_rfc3339()],
    )?;
    load(c, week_start)
}

/// The model's answer as one trimmed paragraph, capped.
pub fn clean(text: &str) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let unquoted = joined.trim_matches(|c: char| c == '"' || c == '“' || c == '”');
    unquoted.chars().take(MAX_SUMMARY_CHARS).collect::<String>().trim().to_string()
}

fn agents_facts(w: &WeekReview, out: &mut Vec<String>) {
    let Some(a) = w.agents.data.as_ref() else { return };
    out.push(format!(
        "Coding agents: {} runs, {} threads finished, {} failed, {} pull requests open.",
        a.runs, a.finished, a.failed, a.prs_open
    ));
    for r in &a.repos {
        out.push(format!("Repo {}: {} runs, {} finished, {} failed.", r.repo, r.runs, r.finished, r.failed));
    }
}

fn training_facts(w: &WeekReview, out: &mut Vec<String>) {
    let Some(t) = w.training.data.as_ref() else { return };
    out.push(format!("Training: {} of {} planned sessions.", t.done, t.planned));
    let prs: Vec<&str> = t.prs.iter().map(|p| p.name.as_str()).collect();
    if !prs.is_empty() {
        out.push(format!("Personal records: {}.", prs.join(", ")));
    }
}

fn study_facts(w: &WeekReview, out: &mut Vec<String>) {
    let Some(s) = w.study.data.as_ref() else { return };
    for g in &s.groups {
        out.push(format!("Study {}: {} of {} blocks.", g.name, g.done, g.planned));
    }
    out.push(format!("SAT questions: {} math, {} reading and writing; {} misses logged.", s.sat.math, s.sat.rw, s.miss_count));
    for b in &s.bluebook {
        let n = |v: Option<i64>| v.map_or("-".to_string(), |x| x.to_string());
        out.push(format!("Bluebook test on {}: R&W {}, Math {}.", b.day, n(b.rw), n(b.math)));
    }
}

fn notes_and_next_facts(w: &WeekReview, out: &mut Vec<String>) {
    if let Some(n) = w.notes.data.as_ref() {
        let titles: Vec<&str> = n.created_pages.iter().map(|p| p.title.as_str()).collect();
        out.push(format!("Notes: {} pages created, {} edited.", n.created, n.edited));
        if !titles.is_empty() {
            out.push(format!("New pages: {}.", titles.join(", ")));
        }
    }
    if let Some(next) = w.next_week.data.as_ref() {
        for t in &next.tests {
            out.push(format!("Next week test on {}: {} ({}).", t.day, t.title, t.course));
        }
        out.push(format!("Next week has {} calendar events.", next.event_count));
    }
}

/// The facts the model sees: counts and titles only. No reflection text,
/// note bodies, email addresses or costs.
pub fn facts(w: &WeekReview) -> String {
    let mut out = vec![format!("Week of {} to {}.", w.week_start, w.week_end)];
    agents_facts(w, &mut out);
    training_facts(w, &mut out);
    study_facts(w, &mut out);
    notes_and_next_facts(w, &mut out);
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn input(a: &str, b: &str, c: &str) -> ReflectionInput {
        ReflectionInput { went_well: a.into(), slipped: b.into(), focus: c.into() }
    }

    #[test]
    fn save_load_and_summary_share_a_row() {
        let db = crate::modules::test_db();
        db.with(|c| {
            assert_eq!(load(c, "2026-10-05")?.went_well, "");
            let r = save(c, "2026-10-05", &input("  Shipped review  ", "Sleep", "SAT math"))?;
            assert_eq!((r.went_well.as_str(), r.focus.as_str()), ("Shipped review", "SAT math"));
            let r = store_summary(c, "2026-10-05", "A steady week.")?;
            assert_eq!(r.summary.as_deref(), Some("A steady week."));
            assert_eq!(r.slipped, "Sleep", "the summary keeps the answers");
            let r = save(c, "2026-10-05", &input("More", "", ""))?;
            assert_eq!(r.summary.as_deref(), Some("A steady week."), "answers keep the summary");
            assert!(load(c, "2026-10-12")?.summary.is_none(), "cached per week");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn a_summary_only_row_is_not_a_saved_reflection() {
        let db = crate::modules::test_db();
        db.with(|c| {
            let r = store_summary(c, "2026-10-19", "A short week.")?;
            assert!(r.updated_at.is_none());
            assert!(save(c, "2026-10-19", &input("Ran twice", "", ""))?.updated_at.is_some());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn the_current_weeks_summary_is_redone_daily() {
        let day = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let at = chrono::Local.from_local_datetime(&day("2026-10-20").and_hms_opt(12, 0, 0).unwrap()).unwrap().to_rfc3339();
        assert!(summary_fresh(Some(&at), "2026-10-19", day("2026-10-20")), "same day");
        assert!(!summary_fresh(Some(&at), "2026-10-19", day("2026-10-22")), "a later day of the same week");
        assert!(summary_fresh(Some(&at), "2026-10-19", day("2026-10-27")), "a finished week's summary is final");
        assert!(!summary_fresh(None, "2026-10-19", day("2026-10-20")));
    }

    #[test]
    fn long_answers_are_rejected() {
        let long = "x".repeat(MAX_FIELD_CHARS + 1);
        assert!(input(&long, "", "").validated().is_err());
        assert!(input("", "", &"y".repeat(MAX_FIELD_CHARS)).validated().is_ok());
    }

    #[test]
    fn clean_joins_and_caps() {
        assert_eq!(clean("\n\"A quiet week.\nTwo sessions.\" "), "A quiet week. Two sessions.");
        assert_eq!(clean(&"word ".repeat(400)).chars().count(), MAX_SUMMARY_CHARS - 1);
    }
}
