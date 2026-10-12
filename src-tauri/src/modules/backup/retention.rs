//! Which backups to keep: the newest 14 daily backups, plus the newest backup
//! of each of the 8 most recent ISO weeks older than those. Count-based, so a
//! month away from the computer never deletes everything.

use std::collections::BTreeSet;

use chrono::{Datelike, NaiveDate};

pub const KEEP_DAILY: usize = 14;
pub const KEEP_WEEKLY: usize = 8;

/// The days to keep out of `days` (any order, duplicates allowed).
pub fn select_keep(days: &[NaiveDate], daily: usize, weekly: usize) -> BTreeSet<NaiveDate> {
    let unique: BTreeSet<NaiveDate> = days.iter().copied().collect();
    let newest_first: Vec<NaiveDate> = unique.into_iter().rev().collect();
    let mut keep: BTreeSet<NaiveDate> = newest_first.iter().take(daily).copied().collect();
    let mut weeks_seen = Vec::new();
    for day in newest_first.iter().skip(daily) {
        if weeks_seen.len() >= weekly {
            break;
        }
        let w = day.iso_week();
        let week = (w.year(), w.week());
        if !weeks_seen.contains(&week) {
            weeks_seen.push(week);
            keep.insert(*day);
        }
    }
    keep
}

/// The days to delete: everything not selected by `select_keep`.
pub fn select_prune(days: &[NaiveDate], daily: usize, weekly: usize) -> Vec<NaiveDate> {
    let keep = select_keep(days, daily, weekly);
    let all: BTreeSet<NaiveDate> = days.iter().copied().collect();
    all.into_iter().filter(|d| !keep.contains(d)).collect()
}

/// For a remote folder listed as `(id, name)`, newest first: the ids to
/// delete. Names that are not ours are left alone; of several files with the
/// same name only `keep_id` (or else the newest) survives; then retention
/// applies by day.
pub fn prune_named(items: &[(String, String)], keep_id: &str) -> Vec<String> {
    let ours: Vec<(&String, &String, NaiveDate)> = items
        .iter()
        .filter_map(|(id, name)| super::naming::parse_archive(name).map(|d| (id, name, d)))
        .collect();
    let mut survivors: Vec<(&String, NaiveDate)> = Vec::new();
    let mut doomed: Vec<String> = Vec::new();
    for (id, name, day) in &ours {
        let has_keep = ours.iter().any(|(i, n, _)| n == name && i.as_str() == keep_id);
        let is_survivor = if has_keep {
            id.as_str() == keep_id
        } else {
            !survivors.iter().any(|(_, d)| d == day)
        };
        if is_survivor {
            survivors.push((*id, *day));
        } else {
            doomed.push((*id).clone());
        }
    }
    let days: Vec<NaiveDate> = survivors.iter().map(|(_, d)| *d).collect();
    let pruned = select_prune(&days, KEEP_DAILY, KEEP_WEEKLY);
    doomed.extend(survivors.iter().filter(|(_, d)| pruned.contains(d)).map(|(id, _)| (*id).clone()));
    doomed
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn run(from: &str, n: i64) -> Vec<NaiveDate> {
        (0..n).map(|i| d(from) - Duration::days(i)).collect()
    }

    #[test]
    fn keeps_everything_when_few() {
        let days = run("2026-10-12", 10);
        assert_eq!(select_keep(&days, KEEP_DAILY, KEEP_WEEKLY).len(), 10);
        assert!(select_prune(&days, KEEP_DAILY, KEEP_WEEKLY).is_empty());
        assert!(select_keep(&[], KEEP_DAILY, KEEP_WEEKLY).is_empty());
    }

    #[test]
    fn hundred_days_keeps_14_daily_and_8_weekly() {
        // 2026-10-12 is a Monday; 100 consecutive daily backups ending there.
        let days = run("2026-10-12", 100);
        let keep = select_keep(&days, KEEP_DAILY, KEEP_WEEKLY);
        assert_eq!(keep.len(), 22);
        let newest: Vec<_> = keep.iter().rev().take(14).copied().collect();
        assert_eq!(newest, run("2026-10-12", 14));
        // The oldest daily is Tue 2026-09-29; its week's newest leftover is Mon 09-28.
        assert!(keep.contains(&d("2026-09-28")));
        // Weekly picks are the newest day (Sunday) of each earlier week.
        assert!(keep.contains(&d("2026-09-27")));
        assert!(keep.contains(&d("2026-08-16")));
        assert!(!keep.contains(&d("2026-08-15")));
        assert!(!keep.contains(&d("2026-08-09")));
        assert!(!keep.contains(&d("2026-09-26")));
        assert_eq!(select_prune(&days, KEEP_DAILY, KEEP_WEEKLY).len(), 78);
    }

    #[test]
    fn sparse_backups_keep_one_per_week() {
        let days = vec![d("2026-10-12"), d("2026-10-05"), d("2026-10-04"), d("2026-09-20"), d("2026-09-01")];
        let keep = select_keep(&days, 2, 2);
        // Daily: 10-12, 10-05. Weekly: 10-04 (week 40), 09-20 (week 38).
        assert_eq!(keep.into_iter().collect::<Vec<_>>(), vec![d("2026-09-20"), d("2026-10-04"), d("2026-10-05"), d("2026-10-12")]);
        assert_eq!(select_prune(&days, 2, 2), vec![d("2026-09-01")]);
    }

    #[test]
    fn remote_prune_drops_same_day_duplicates_and_old_days() {
        let item = |id: &str, day: NaiveDate| (id.to_string(), super::super::naming::archive_name(day));
        let mut items: Vec<(String, String)> = vec![
            ("older-dup".into(), super::super::naming::archive_name(d("2026-10-12"))),
            ("notes".into(), "notes.txt".into()),
        ];
        items.insert(0, item("new", d("2026-10-12")));
        for (i, day) in run("2026-10-11", 80).into_iter().enumerate() {
            items.push(item(&format!("f{i}"), day));
        }
        let doomed = prune_named(&items, "new");
        assert!(doomed.contains(&"older-dup".to_string()));
        assert!(!doomed.contains(&"new".to_string()));
        assert!(!doomed.contains(&"notes".to_string()));
        // 81 distinct days survive dedup; retention keeps 14 + 8.
        assert_eq!(doomed.len(), 1 + 81 - 22);
    }

    #[test]
    fn duplicates_and_order_do_not_matter() {
        let days = vec![d("2026-10-01"), d("2026-10-03"), d("2026-10-01"), d("2026-10-02")];
        let keep = select_keep(&days, 2, 0);
        assert_eq!(keep.into_iter().collect::<Vec<_>>(), vec![d("2026-10-02"), d("2026-10-03")]);
        assert_eq!(select_prune(&days, 2, 0), vec![d("2026-10-01")]);
    }
}
