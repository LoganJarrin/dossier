//! Universal ⌘K search: fans out to each module's `search`, caps each
//! source, ranks (exact title > prefix > contains > body) and groups the
//! results. The item shape and text helpers live in `core::search`.

use std::time::Instant;

use chrono::{DateTime, Utc};
use rusqlite::Connection;
use serde::Serialize;

pub use crate::core::search::*;
use crate::core::error::{AppError, AppResult};
use crate::modules::{agents, integrations, notes, study, workouts};

pub const MAX_QUERY_CHARS: usize = 200;
pub const DEFAULT_CAP: u32 = 5;
pub const MAX_CAP: u32 = 20;
/// Group keys and labels in default display order.
pub const GROUPS: [(&str, &str); 8] = [
    ("notes", "Notes"),
    ("agents", "Agents"),
    ("calendar", "Calendar"),
    ("mail", "Mail"),
    ("study", "Study"),
    ("training", "Training"),
    ("news", "AI news"),
    ("comments", "Comments"),
];

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SearchGroup {
    pub key: &'static str,
    pub label: &'static str,
    pub items: Vec<SearchItem>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    pub query: String,
    pub groups: Vec<SearchGroup>,
    pub took_ms: u64,
}

/// Validate the raw query; `None` means "nothing to search".
pub fn normalise_query(query: &str) -> AppResult<Option<String>> {
    if query.chars().count() > MAX_QUERY_CHARS {
        return Err(AppError::invalid(format!("Search text can be at most {MAX_QUERY_CHARS} characters.")));
    }
    let q = clean_text(query);
    Ok(if q.is_empty() { None } else { Some(q) })
}

/// Sort by rank then newest, keep the best entry per (kind, id), cap, and
/// group. Groups are ordered by their best rank, then by `GROUPS` order.
pub fn group_items(items: Vec<SearchItem>, cap: usize) -> Vec<SearchGroup> {
    let mut groups: Vec<SearchGroup> = Vec::new();
    for (key, label) in GROUPS {
        let mut its: Vec<SearchItem> = items.iter().filter(|i| i.group == key).cloned().collect();
        // Newest first within a rank; stable so source order breaks ties.
        its.sort_by(|a, b| b.date.cmp(&a.date));
        its.sort_by_key(|i| i.rank);
        let mut seen: Vec<(&'static str, String)> = Vec::new();
        its.retain(|i| {
            let k = (i.kind, i.id.clone());
            if seen.contains(&k) {
                false
            } else {
                seen.push(k);
                true
            }
        });
        its.truncate(cap);
        if !its.is_empty() {
            groups.push(SearchGroup { key, label, items: its });
        }
    }
    groups.sort_by_key(|g| g.items.first().map(|i| i.rank).unwrap_or(u8::MAX));
    groups
}

/// Run every source for `query`, `cap` results per source and per group.
pub fn search(c: &Connection, query: &str, cap: u32, now: DateTime<Utc>) -> AppResult<SearchResults> {
    let started = Instant::now();
    let Some(q) = normalise_query(query)? else {
        return Ok(SearchResults { query: String::new(), groups: Vec::new(), took_ms: 0 });
    };
    let cap = cap.clamp(1, MAX_CAP);
    let p = Pattern::new(&q);
    let cap = cap as i64;
    let mut items: Vec<SearchItem> = Vec::new();
    gather(&mut items, "notes", notes::search::items(c, &p, cap));
    gather(&mut items, "agents", agents::search::search(c, &p, cap));
    gather(&mut items, "integrations", integrations::search::search(c, &p, cap, now));
    gather(&mut items, "training", workouts::search::search(c, &p, cap));
    gather(&mut items, "study", study::search::search(c, &p, cap));
    Ok(SearchResults {
        query: q,
        groups: group_items(items, cap as usize),
        took_ms: started.elapsed().as_millis() as u64,
    })
}
