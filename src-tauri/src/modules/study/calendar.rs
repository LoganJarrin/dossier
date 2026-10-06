//! The imported school calendar: class detection, the period grid, upcoming
//! summatives, and the merged day list (ports of `lib/calendar.ts`, `lib/week.ts`
//! and `pages/calendar/useCalendarItems.ts`).

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::vocab::course_kind_of;
use crate::core::day;
use crate::core::personal::{self, School};

/// How the school calendar names its periods (`[study.school]`).
fn school() -> &'static School {
    &personal::get().study.school
}

fn starts(title: &str, prefix: Option<&str>) -> bool {
    prefix.is_some_and(|p| title.starts_with(p))
}

/// One imported event, as it appears in Google Calendar. All-day has empty times.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CalEvent {
    #[serde(rename = "d")]
    pub day: String,
    #[serde(rename = "s", default)]
    pub start: String,
    #[serde(rename = "e", default)]
    pub end: String,
    #[serde(rename = "t")]
    pub title: String,
    #[serde(rename = "l", default)]
    pub location: String,
}

pub fn is_all_day(e: &CalEvent) -> bool {
    e.start.is_empty()
}

/// Scheduled classes carry a section number: "English 11 (1)", "Help (11)".
pub fn is_class_title(title: &str) -> bool {
    let Some(inner) = title.strip_suffix(')') else { return false };
    let Some(open) = inner.rfind('(') else { return false };
    let digits = &inner[open + 1..];
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

pub fn is_class(e: &CalEvent) -> bool {
    !is_all_day(e) && is_class_title(&e.title)
}

/// The configured free period: nothing is assigned to it.
pub fn is_free_period(title: &str) -> bool {
    free_in(school(), title)
}

fn free_in(s: &School, title: &str) -> bool {
    s.free_period
        .as_deref()
        .and_then(|p| title.strip_prefix(p))
        .is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
}

pub fn display_title(title: &str) -> String {
    if is_free_period(title) { "Free period".to_string() } else { title.to_string() }
}

/// The all-day office marker is shown as a corner tag, not as an item.
pub fn is_office_marker(e: &CalEvent) -> bool {
    is_all_day(e) && school().office_marker.as_deref() == Some(e.title.as_str())
}

pub fn is_assessment_title(title: &str) -> bool {
    let t = title.to_lowercase();
    ["summative", "test", "quiz", "exam"].iter().any(|w| t.contains(w))
}

pub fn is_school_day(events_on_day: &[CalEvent]) -> bool {
    events_on_day.iter().any(is_class)
}

/// A weekday with no classes while the imported calendar still has classes after it.
pub fn is_no_school_weekday(day: NaiveDate, school: bool, last_imported_day: &str) -> bool {
    !day::is_weekend(day) && !school && day::fmt(day).as_str() <= last_imported_day
}

/// Every class title in the school year containing `today`, for the class picker.
pub fn class_titles(events: &[CalEvent], today: NaiveDate) -> Vec<String> {
    let year: i32 = day::fmt(today)[..4].parse().unwrap_or(2026);
    let month: u32 = day::fmt(today)[5..7].parse().unwrap_or(1);
    let year_start = format!("{}-08-01", if month < 8 { year - 1 } else { year });
    let mut titles: Vec<String> = events
        .iter()
        .filter(|e| e.day >= year_start && is_class(e))
        .filter(|e| {
            let s = school();
            !starts(&e.title, s.advisory.as_deref()) && !starts(&e.title, s.tutorial.as_deref()) && !is_free_period(&e.title)
        })
        .map(|e| e.title.clone())
        .collect();
    titles.sort();
    titles.dedup();
    titles
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Summative {
    pub day: String,
    pub title: String,
    pub kind: Option<&'static str>,
    pub in_days: i64,
}

/// Non-class events in `[today, today + window]` whose title reads like an assessment.
pub fn upcoming_summatives(events: &[CalEvent], today: NaiveDate, window: i64) -> Vec<Summative> {
    events
        .iter()
        .filter_map(|e| {
            let out = day::days_between(today, day::parse(&e.day)?);
            let hit = (0..=window).contains(&out) && !is_class(e) && is_assessment_title(&e.title);
            hit.then(|| Summative { day: e.day.clone(), title: e.title.clone(), kind: course_kind_of(&e.title), in_days: out })
        })
        .collect()
}

// ---------------------------------------------------------------- period grid

/// The period grid's rows as `(key, label)`: numbered periods, the tutorial
/// and advisory periods (labelled by their prefix), and lunch.
pub fn slots() -> Vec<(String, String)> {
    slots_in(school())
}

pub(crate) fn slots_in(s: &School) -> Vec<(String, String)> {
    s.slots
        .iter()
        .map(|k| {
            let label = match k.as_str() {
                "tutorial" => s.tutorial.clone().unwrap_or_default(),
                "advisory" => s.advisory.clone().unwrap_or_default(),
                "lunch" => "Lunch".to_string(),
                p => format!("Period {}", p.trim_start_matches('p')),
            };
            (k.clone(), label)
        })
        .collect()
}

/// The 0-based period a `p<N>` slot holds.
fn period_index(slot: &str) -> Option<usize> {
    slot.strip_prefix('p')?.parse::<usize>().ok()?.checked_sub(1)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum Cell {
    Empty,
    Free,
    Event { title: String, start: String, end: String, room: String, free: bool },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GridDay {
    pub date: String,
    pub school: bool,
    /// One cell per entry of [`slots`], in order.
    pub cells: Vec<Cell>,
    pub other: Vec<CalEvent>,
}

/// Back-to-back events with the same title are one sitting (the AP extended period).
fn merge_adjacent(events: Vec<CalEvent>) -> Vec<CalEvent> {
    let mut out: Vec<CalEvent> = Vec::new();
    for e in events {
        match out.last_mut() {
            Some(prev) if prev.title == e.title && prev.end == e.start => prev.end = e.end,
            _ => out.push(e),
        }
    }
    out
}

fn to_cell_in(s: &School, e: &CalEvent) -> Cell {
    let free = free_in(s, &e.title);
    Cell::Event {
        title: if free { "Free period".to_string() } else { e.title.clone() },
        start: e.start.clone(),
        end: e.end.clone(),
        room: if free { String::new() } else { e.location.clone() },
        free,
    }
}

/// One school day laid onto the period grid. Lunch is read off the gap between
/// advisory and the period after the lunch row rather than typed in.
pub fn grid_day(date: &str, events_on_day: &[CalEvent]) -> GridDay {
    grid_day_in(school(), date, events_on_day)
}

fn grid_day_in(s: &School, date: &str, events_on_day: &[CalEvent]) -> GridDay {
    let timed = |e: &&CalEvent| !is_all_day(e);
    if !is_school_day(events_on_day) {
        let other = events_on_day.iter().filter(timed).cloned().collect();
        return GridDay { date: date.to_string(), school: false, cells: vec![Cell::Empty; s.slots.len()], other };
    }
    let mut classes: Vec<CalEvent> = events_on_day.iter().filter(|e| is_class(e)).cloned().collect();
    classes.sort_by(|a, b| a.start.cmp(&b.start));
    let classes = merge_adjacent(classes);

    let has = |slot: &str| s.slots.iter().any(|k| k == slot);
    let tutorial = classes.iter().position(|e| starts(&e.title, s.tutorial.as_deref())).filter(|_| has("tutorial"));
    let advisory = classes.iter().position(|e| starts(&e.title, s.advisory.as_deref())).filter(|_| has("advisory"));
    let mut periods = Vec::new();
    let mut extra_advisory = Vec::new();
    for (i, e) in classes.iter().enumerate() {
        if Some(i) == tutorial || Some(i) == advisory {
            continue;
        }
        if starts(&e.title, s.advisory.as_deref()) {
            extra_advisory.push(e.clone());
        } else {
            periods.push(e.clone());
        }
    }
    let to_cell = |e: &CalEvent| to_cell_in(s, e);
    let advisory_ev = advisory.map(|i| &classes[i]);
    let after_lunch = s.slots.iter().skip_while(|k| *k != "lunch").find_map(|k| period_index(k)).and_then(|i| periods.get(i));
    let cells = s
        .slots
        .iter()
        .map(|k| match k.as_str() {
            "tutorial" => tutorial.map(|i| to_cell(&classes[i])).unwrap_or(Cell::Empty),
            "advisory" => advisory_ev.map(to_cell).unwrap_or(Cell::Empty),
            "lunch" => match (advisory_ev, after_lunch) {
                (Some(a), Some(next)) if a.end < next.start => Cell::Event {
                    title: "Lunch".into(),
                    start: a.end.clone(),
                    end: next.start.clone(),
                    room: String::new(),
                    free: false,
                },
                _ => Cell::Empty,
            },
            p => period_index(p).and_then(|i| periods.get(i)).map(to_cell).unwrap_or(Cell::Free),
        })
        .collect();
    let shown = s.slots.iter().filter(|k| period_index(k).is_some()).count();
    let mut other: Vec<CalEvent> = periods.iter().skip(shown).cloned().collect();
    other.extend(extra_advisory);
    other.extend(events_on_day.iter().filter(timed).filter(|e| !is_class(e)).cloned());
    other.sort_by(|a, b| a.start.cmp(&b.start));
    GridDay { date: date.to_string(), school: true, cells, other }
}

// ---------------------------------------------------------------- merged items

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CalItem {
    pub key: String,
    /// "google" (imported), "mine" (written by hand), or "assessment".
    pub source: &'static str,
    pub start: String,
    pub end: String,
    pub title: String,
    pub detail: String,
    pub test: bool,
    pub event_id: Option<i64>,
    pub assessment_id: Option<i64>,
}

pub fn google_items(day: &str, events: &[CalEvent]) -> Vec<CalItem> {
    events
        .iter()
        .filter(|e| !is_office_marker(e))
        .enumerate()
        .map(|(i, e)| CalItem {
            key: format!("g{day}{i}"),
            source: "google",
            start: e.start.clone(),
            end: e.end.clone(),
            title: display_title(&e.title),
            detail: if is_free_period(&e.title) { String::new() } else { e.location.clone() },
            test: false,
            event_id: None,
            assessment_id: None,
        })
        .collect()
}

/// All-day first, then by start time; within a time, own entries before imported ones.
pub fn sort_items(items: &mut [CalItem]) {
    items.sort_by(|a, b| a.start.cmp(&b.start).then((a.source == "google").cmp(&(b.source == "google"))));
}

/// Where a test or event written into the calendar is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    Assessment(i64),
    Event,
}

/// A test whose class maps to a tracked course becomes that course's assessment.
/// `courses` is `(id, kind)` for every non-archived course.
pub fn route_entry(kind: &str, class_name: &str, courses: &[(i64, Option<String>)]) -> Route {
    if kind != "test" {
        return Route::Event;
    }
    let Some(k) = course_kind_of(class_name) else { return Route::Event };
    courses
        .iter()
        .find(|(_, ck)| ck.as_deref() == Some(k))
        .map(|(id, _)| Route::Assessment(*id))
        .unwrap_or(Route::Event)
}

#[cfg(test)]
#[path = "calendar_tests.rs"]
mod tests;
