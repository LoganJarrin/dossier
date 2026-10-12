//! Pure mapping from study blocks to Google Calendar events, and the diff of
//! what should be on the "Dossier · Study" calendar against what is there.
//! Only blocks the schedule gives clock times are put on the calendar.

use std::collections::{HashMap, HashSet};

use chrono::{NaiveDate, NaiveTime};

use crate::modules::integrations::google::calendar_write::{EventBody, RemoteEvent};
use crate::core::text::fnv1a_hex;

/// The `dossierApp` value on every study event.
pub const APP: &str = "study";
pub const CALENDAR_NAME: &str = "Dossier · Study";
pub const POPUP_MINUTES: u32 = 5;
pub const DONE_PREFIX: &str = "✓ ";
const NOTE: &str = "From your Dossier study plan. Tick blocks off in Dossier; edits made here are replaced on the next sync.";

/// One block on one day, as Today would show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedBlock {
    pub day: NaiveDate,
    pub key: String,
    pub label: String,
    pub detail: String,
    pub times: Option<(NaiveTime, NaiveTime)>,
    pub done: bool,
}

/// The id that keys a block across syncs: `study:<day>:<key>`.
pub fn dossier_id(day: NaiveDate, key: &str) -> String {
    format!("{APP}:{}:{key}", day.format("%Y-%m-%d"))
}

/// The event for a timed block in `time_zone`; None for untimed blocks.
pub fn to_event(b: &PlannedBlock, time_zone: &str) -> Option<EventBody> {
    let (start, end) = b.times?;
    let summary = if b.done { format!("{DONE_PREFIX}{}", b.label) } else { b.label.clone() };
    let description = format!("{}\n\n{NOTE}", b.detail);
    let (start, end) = (b.day.and_time(start), b.day.and_time(end));
    let fingerprint = fnv1a_hex(&format!(
        "{summary}\u{1f}{description}\u{1f}{start}\u{1f}{end}\u{1f}{time_zone}\u{1f}{POPUP_MINUTES}"
    ));
    Some(EventBody {
        app: APP.into(),
        dossier_id: dossier_id(b.day, &b.key),
        fingerprint,
        summary,
        description,
        start,
        end,
        time_zone: time_zone.to_string(),
        popup_minutes: POPUP_MINUTES,
    })
}

/// What a sync has to do. `keep` and `update` carry the Google event id.
#[derive(Debug, Default, PartialEq)]
pub struct SyncPlan {
    pub create: Vec<EventBody>,
    pub update: Vec<(String, EventBody)>,
    pub keep: Vec<(String, EventBody)>,
    pub delete: Vec<String>,
}

/// Match desired events to existing ones by `dossier_id`: missing ones are
/// created, changed ones updated, unchanged ones kept; duplicates, events for
/// blocks that disappeared and untagged events are deleted.
pub fn diff(desired: &[EventBody], existing: &[RemoteEvent]) -> SyncPlan {
    let mut by_id: HashMap<&str, Vec<&RemoteEvent>> = HashMap::new();
    let mut plan = SyncPlan::default();
    for e in existing {
        match e.dossier_id.as_deref() {
            Some(id) => by_id.entry(id).or_default().push(e),
            None => plan.delete.push(e.event_id.clone()),
        }
    }
    let mut wanted: HashSet<&str> = HashSet::new();
    for d in desired {
        if !wanted.insert(d.dossier_id.as_str()) {
            continue;
        }
        let Some(found) = by_id.get(d.dossier_id.as_str()) else {
            plan.create.push(d.clone());
            continue;
        };
        let (first, extra) = (found[0], &found[1..]);
        plan.delete.extend(extra.iter().map(|e| e.event_id.clone()));
        if first.fingerprint.as_deref() == Some(d.fingerprint.as_str()) {
            plan.keep.push((first.event_id.clone(), d.clone()));
        } else {
            plan.update.push((first.event_id.clone(), d.clone()));
        }
    }
    for e in existing {
        if e.dossier_id.as_deref().is_some_and(|id| !wanted.contains(id)) {
            plan.delete.push(e.event_id.clone());
        }
    }
    plan.delete.sort();
    plan.delete.dedup();
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::study::schedule::schedule_for;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    /// A block with the times Tuesday's schedule gives that key.
    fn block(day: &str, key: &str, label: &str, done: bool) -> PlannedBlock {
        let times = schedule_for(2, true).blocks.into_iter().find(|b| b.key == key).and_then(|b| b.times);
        PlannedBlock { day: d(day), key: key.into(), label: label.into(), detail: "5:00–6:30".into(), times, done }
    }

    fn remote(event_id: &str, dossier_id: Option<&str>, fp: Option<&str>) -> RemoteEvent {
        RemoteEvent {
            event_id: event_id.into(),
            dossier_id: dossier_id.map(str::to_string),
            fingerprint: fp.map(str::to_string),
        }
    }

    #[test]
    fn maps_a_block_to_an_event() {
        let e = to_event(&block("2026-10-13", "e", "Deep block", false), "Asia/Jakarta").unwrap();
        assert_eq!(e.dossier_id, "study:2026-10-13:e");
        assert_eq!(e.summary, "Deep block");
        assert_eq!(e.start, d("2026-10-13").and_hms_opt(17, 0, 0).unwrap());
        assert_eq!(e.end, d("2026-10-13").and_hms_opt(18, 30, 0).unwrap());
        assert_eq!((e.popup_minutes, e.app.as_str(), e.time_zone.as_str()), (5, "study", "Asia/Jakarta"));
        assert!(e.description.starts_with("5:00–6:30\n\n"));
        let done = to_event(&block("2026-10-13", "e", "Deep block", true), "Asia/Jakarta").unwrap();
        assert_eq!(done.summary, "✓ Deep block");
        assert_ne!(done.fingerprint, e.fingerprint, "ticking a block changes the event");
        assert!(to_event(&block("2026-10-13", "vid", "History videos", false), "UTC").is_none());
    }

    #[test]
    fn monday_has_no_morning_event() {
        // 2026-10-12 is a Monday: the schedule gives no "m" block, so no morning event.
        let blocks = schedule_for(1, true).blocks;
        assert!(blocks.iter().all(|b| b.key != "m"));
        let events: Vec<_> = blocks
            .iter()
            .map(|b| PlannedBlock {
                day: d("2026-10-12"),
                key: b.key.into(),
                label: b.label.clone(),
                detail: b.detail.clone(),
                times: b.times,
                done: false,
            })
            .filter_map(|b| to_event(&b, "UTC"))
            .collect();
        assert!(events.iter().all(|e| e.start.time() >= NaiveTime::from_hms_opt(9, 0, 0).unwrap()));
    }

    #[test]
    fn diff_creates_updates_keeps_and_deletes() {
        let a = to_event(&block("2026-10-13", "e", "Deep block", false), "UTC").unwrap();
        let b = to_event(&block("2026-10-13", "s", "SAT session", true), "UTC").unwrap();
        let c = to_event(&block("2026-10-14", "e", "Deep block", false), "UTC").unwrap();
        let existing = vec![
            remote("g-a", Some(&a.dossier_id), Some(&a.fingerprint)),
            remote("g-b", Some(&b.dossier_id), Some("stale")),
            remote("g-b2", Some(&b.dossier_id), Some(&b.fingerprint)),
            remote("g-gone", Some("study:2026-10-13:m"), Some("x")),
            remote("g-untagged", None, None),
        ];
        let plan = diff(&[a.clone(), b.clone(), c.clone()], &existing);
        assert_eq!(plan.create, vec![c]);
        assert_eq!(plan.update, vec![("g-b".to_string(), b)]);
        assert_eq!(plan.keep, vec![("g-a".to_string(), a)]);
        assert_eq!(plan.delete, vec!["g-b2", "g-gone", "g-untagged"]);
    }

    #[test]
    fn diff_of_nothing_against_nothing_is_empty() {
        assert_eq!(diff(&[], &[]), SyncPlan::default());
        let a = to_event(&block("2026-10-13", "e", "Deep block", false), "UTC").unwrap();
        let plan = diff(&[a.clone(), a.clone()], &[]);
        assert_eq!(plan.create.len(), 1, "a repeated desired id is created once");
    }
}
