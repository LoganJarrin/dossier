//! What today asks of you: the weekly timetable from the personal config's
//! `[study.schedule]`, one template per weekday. Block keys are stored in
//! `study_day_blocks`, so renaming one orphans its history: add a new key instead.

use chrono::NaiveTime;
use serde::Serialize;

use crate::core::personal::{self, BlockTemplate, DayTemplate, Schedule};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Block {
    pub key: &'static str,
    pub label: String,
    pub detail: String,
    /// Clock times for a timed block; None for an untimed one.
    #[serde(skip)]
    pub times: Option<(NaiveTime, NaiveTime)>,
    /// What the block serves: a course kind, or "deep", "sat", "build", "other".
    #[serde(skip)]
    pub group: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DaySchedule {
    pub label: &'static str,
    pub blocks: Vec<Block>,
}

/// A weekday with no template in the config (only when `[study.schedule]` is empty).
const NO_PLAN: &str = "No plan";
const DAY_NAMES: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

fn the_schedule() -> &'static Schedule {
    &personal::get().study.schedule
}

fn hm(t: &Option<String>) -> Option<NaiveTime> {
    t.as_deref().and_then(|t| NaiveTime::parse_from_str(t, "%H:%M").ok())
}

fn block(b: &'static BlockTemplate) -> Block {
    Block {
        key: b.key.as_str(),
        label: b.label.clone(),
        detail: b.detail.clone(),
        times: hm(&b.start).zip(hm(&b.end)),
        group: b.group.as_str(),
    }
}

fn template(s: &'static Schedule, dow: u32) -> Option<&'static DayTemplate> {
    let name = DAY_NAMES.get(dow as usize)?;
    s.days.iter().find(|t| t.days.iter().any(|d| d == name))
}

/// The day's before-school block (`morning = true`), if its template has one.
pub fn morning_block_in(s: &'static Schedule, dow: u32) -> Option<Block> {
    template(s, dow)?.blocks.iter().find(|b| b.morning).map(block)
}

/// `dow` is 0 = Sunday … 6 = Saturday. On a weekday the school calendar
/// marks as having no classes, `school_only` blocks drop out and the
/// template's `no_school_label` names the day; weekends ignore the flag.
pub fn schedule_in(s: &'static Schedule, dow: u32, school_day: bool) -> DaySchedule {
    let Some(t) = template(s, dow) else { return DaySchedule { label: NO_PLAN, blocks: Vec::new() } };
    let no_school = (1..=5).contains(&dow) && !school_day;
    let label = if no_school { t.no_school_label.as_deref().unwrap_or(t.label.as_str()) } else { t.label.as_str() };
    DaySchedule { label, blocks: t.blocks.iter().filter(|b| !(no_school && b.school_only)).map(block).collect() }
}

/// [`morning_block_in`] for the loaded personal config.
pub fn morning_block(dow: u32) -> Option<Block> {
    morning_block_in(the_schedule(), dow)
}

/// [`schedule_in`] for the loaded personal config.
pub fn schedule_for(dow: u32, school_day: bool) -> DaySchedule {
    schedule_in(the_schedule(), dow, school_day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(s: &DaySchedule) -> Vec<&str> {
        s.blocks.iter().map(|b| b.key).collect()
    }

    #[test]
    fn weekends_are_fixed() {
        assert_eq!(keys(&schedule_for(6, true)), ["build", "gym", "flex"]);
        assert_eq!(keys(&schedule_for(6, false)), ["build", "gym", "flex"], "weekends ignore the school flag");
        assert_eq!(keys(&schedule_for(0, false)), ["build", "satsec", "review"]);
    }

    #[test]
    fn tuesday_is_a_help_session_day() {
        let s = schedule_for(2, true);
        assert_eq!(s.label, "Weekday · help session");
        assert_eq!(keys(&s), ["m", "t", "vid", "e", "s"]);
        assert_eq!(s.blocks[0].label, "Calculus morning");
        assert_eq!(s.blocks[1].label, "Help session — Calculus");
        assert_eq!(s.blocks[4].label, "History session");
    }

    #[test]
    fn mwf_have_no_morning_block() {
        for dow in [1, 3, 5] {
            assert!(schedule_for(dow, true).blocks.iter().all(|b| b.key != "m"));
            assert!(morning_block(dow).is_none());
        }
        assert_eq!(schedule_for(4, true).blocks[0].label, "Physics morning");
        assert_eq!(morning_block(4).map(|b| b.label).as_deref(), Some("Physics morning"));
        assert_eq!(schedule_for(3, true).blocks.last().unwrap().label, "SAT session");
    }

    fn twelve_hour(t: NaiveTime) -> String {
        t.format("%-I:%M").to_string()
    }

    /// The clock times must agree with the detail text the plan shows.
    #[test]
    fn block_times_match_the_detail_text() {
        let mut timed_keys = std::collections::HashSet::new();
        for dow in 0..7 {
            for school in [true, false] {
                for b in schedule_for(dow, school).blocks {
                    let Some((start, end)) = b.times else { continue };
                    timed_keys.insert(b.key);
                    assert!(b.detail.starts_with(&twelve_hour(start)), "{} starts {}", b.key, b.detail);
                    if let Some(rest) = b.detail.strip_prefix(&format!("{}–", twelve_hour(start))) {
                        assert!(rest.starts_with(&twelve_hour(end)), "{} ends {}", b.key, b.detail);
                    }
                    assert!(start < end);
                }
            }
        }
        assert_eq!(timed_keys.len(), 6);
    }

    #[test]
    fn blocks_name_what_they_serve() {
        let group = |dow, key| schedule_for(dow, true).blocks.into_iter().find(|b| b.key == key).map(|b| b.group);
        assert_eq!(group(2, "m"), Some("precalc"));
        assert_eq!(group(4, "t"), Some("physics"));
        assert_eq!(group(2, "s"), Some("history"));
        assert_eq!(group(1, "s"), Some("sat"));
        assert_eq!(group(3, "vid"), Some("history"));
        assert_eq!(group(5, "e"), Some("deep"));
        assert_eq!(group(0, "satsec"), Some("sat"));
        assert_eq!(group(6, "gym"), Some("other"));
        assert_eq!(group(6, "flex"), Some("build"));
    }

    #[test]
    fn no_school_drops_school_only_blocks() {
        let s = schedule_for(4, false);
        assert_eq!(s.label, "Weekday · no school");
        assert_eq!(keys(&s), ["m", "e", "s"]);
        assert_eq!(s.blocks[2].label, "History session");
    }

    #[test]
    fn an_empty_schedule_plans_nothing() {
        let empty: &'static Schedule = Box::leak(Box::default());
        let s = schedule_in(empty, 2, true);
        assert_eq!((s.label, s.blocks.len()), (NO_PLAN, 0));
        assert!(morning_block_in(empty, 2).is_none());
    }
}
