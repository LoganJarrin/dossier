//! Everything the tracker judges you by (port of `src/lib/stats.ts`), plus the
//! weekly SAT volume rollup. Plain input-to-output so each rule is unit-tested.

use chrono::NaiveDate;
use serde::Serialize;

use crate::core::day;
use super::vocab::{SatSection, CAUSES};

/// Fraction of a bar to fill, clamped to `[0, 1]`.
pub fn progress_fraction(value: f64, target: f64) -> f64 {
    if target <= 0.0 {
        return 0.0;
    }
    (value / target).clamp(0.0, 1.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum Trajectory {
    Improving,
    Flat,
    Declining,
}

/// Halves must diverge by more than 5% of the overall mean. Relative because the
/// scale varies (1–4 standards, percentages, 200–800 sections).
const TRAJECTORY_THRESHOLD: f64 = 0.05;

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

/// Direction across scores, oldest first. Fewer than three points is not a trend.
pub fn trajectory(scores: &[f64]) -> Option<Trajectory> {
    if scores.len() < 3 {
        return None;
    }
    let overall = mean(scores);
    if overall <= 0.0 {
        return Some(Trajectory::Flat);
    }
    let mid = scores.len() / 2;
    let relative = (mean(&scores[mid..]) - mean(&scores[..mid])) / overall;
    Some(if relative > TRAJECTORY_THRESHOLD {
        Trajectory::Improving
    } else if relative < -TRAJECTORY_THRESHOLD {
        Trajectory::Declining
    } else {
        Trajectory::Flat
    })
}

/// How brightly evidence renders by age. Old evidence dims, never disappears.
pub fn recency_opacity(date: NaiveDate, today: NaiveDate) -> f64 {
    let age = day::days_between(date, today).max(0);
    match age {
        0..=14 => 1.0,
        15..=30 => 0.85,
        31..=60 => 0.68,
        _ => 0.52,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DomainPattern {
    pub domain: String,
    pub total: i64,
    /// Counts in `CAUSES` order.
    pub counts: [i64; 4],
    /// Whole percents in `CAUSES` order.
    pub shares: [i64; 4],
    pub dominant: &'static str,
}

/// Misses grouped by domain with the dominant cause, largest domain first.
/// Ties keep first-seen order; the dominant cause is the first maximum in `CAUSES`.
pub fn aggregate_errors<'a>(errors: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<DomainPattern> {
    let mut rows: Vec<(String, [i64; 4])> = Vec::new();
    for (domain, cause) in errors {
        let Some(ci) = CAUSES.iter().position(|c| *c == cause) else { continue };
        match rows.iter_mut().find(|(d, _)| d == domain) {
            Some((_, counts)) => counts[ci] += 1,
            None => {
                let mut counts = [0; 4];
                counts[ci] = 1;
                rows.push((domain.to_string(), counts));
            }
        }
    }
    let mut out: Vec<DomainPattern> = rows
        .into_iter()
        .map(|(domain, counts)| {
            let total: i64 = counts.iter().sum();
            let mut best = 0;
            for i in 1..4 {
                if counts[i] > counts[best] {
                    best = i;
                }
            }
            let shares = counts.map(|n| ((100.0 * n as f64) / total as f64).round() as i64);
            DomainPattern { domain, total, counts, shares, dominant: CAUSES[best] }
        })
        .collect();
    out.sort_by(|a, b| b.total.cmp(&a.total));
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SpacingWarning {
    pub earlier: String,
    pub later: String,
    pub gap: i64,
}

/// The first pair of official tests closer together than the spacing rule allows.
pub fn bluebook_spacing_warning(days: &[NaiveDate], min_gap_days: i64) -> Option<SpacingWarning> {
    let mut sorted = days.to_vec();
    sorted.sort();
    sorted.windows(2).find_map(|w| {
        let gap = day::days_between(w[0], w[1]);
        (gap <= min_gap_days).then(|| SpacingWarning { earlier: day::fmt(w[0]), later: day::fmt(w[1]), gap })
    })
}

/// Fraction of a day's recorded blocks that were ticked; no blocks reads as 0
/// (rendered empty, exactly like a day that has not happened yet).
pub fn day_completion(blocks: &[bool]) -> f64 {
    if blocks.is_empty() {
        return 0.0;
    }
    blocks.iter().filter(|b| **b).count() as f64 / blocks.len() as f64
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WeekVolume {
    pub week: String,
    pub monday: String,
    pub math: i64,
    pub rw: i64,
    pub total: i64,
}

/// Questions logged per ISO week for the `weeks` weeks ending with `today`'s week.
/// Entries are `(day, section, delta)` bumps; baselines must be filtered out first.
pub fn weekly_volume(entries: &[(NaiveDate, SatSection, i64)], today: NaiveDate, weeks: i64) -> Vec<WeekVolume> {
    let this_monday = day::monday_of(today);
    (0..weeks)
        .map(|i| {
            let monday = day::shift(this_monday, -7 * (weeks - 1 - i));
            let sunday = day::shift(monday, 6);
            let mut math = 0;
            let mut rw = 0;
            for (day, section, delta) in entries {
                if *day >= monday && *day <= sunday {
                    match section {
                        SatSection::Math => math += delta,
                        SatSection::Rw => rw += delta,
                    }
                }
            }
            WeekVolume { week: day::iso_week_key(monday), monday: day::fmt(monday), math, rw, total: math + rw }
        })
        .collect()
}

/// First day of an error-pattern window of `weeks` weeks ending today.
pub fn window_start(today: NaiveDate, weeks: i64) -> NaiveDate {
    day::shift(today, -(weeks * 7) + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        day::parse(s).unwrap()
    }

    #[test]
    fn progress_clamps() {
        assert_eq!(progress_fraction(750.0, 1500.0), 0.5);
        assert_eq!(progress_fraction(2000.0, 1500.0), 1.0);
        assert_eq!(progress_fraction(5.0, 0.0), 0.0);
    }

    #[test]
    fn trajectory_is_scale_relative() {
        assert_eq!(trajectory(&[3.0, 3.0]), None);
        assert_eq!(trajectory(&[2.0, 3.0, 3.5, 4.0]), Some(Trajectory::Improving));
        assert_eq!(trajectory(&[4.0, 3.0, 2.0]), Some(Trajectory::Declining));
        assert_eq!(trajectory(&[80.0, 82.0, 81.0, 83.0]), Some(Trajectory::Flat));
        assert_eq!(trajectory(&[0.0, 0.0, 0.0]), Some(Trajectory::Flat));
    }

    #[test]
    fn recency_steps() {
        let today = d("2026-10-06");
        assert_eq!(recency_opacity(d("2026-10-10"), today), 1.0);
        assert_eq!(recency_opacity(d("2026-09-22"), today), 1.0);
        assert_eq!(recency_opacity(d("2026-09-21"), today), 0.85);
        assert_eq!(recency_opacity(d("2026-08-20"), today), 0.68);
        assert_eq!(recency_opacity(d("2026-01-01"), today), 0.52);
    }

    #[test]
    fn error_patterns() {
        let rows = [
            ("Algebra", "careless"),
            ("Geo/Trig", "concept gap"),
            ("Geo/Trig", "concept gap"),
            ("Geo/Trig", "timing"),
            ("Algebra", "misread"),
            ("PSTD", "nonsense"),
        ];
        let p = aggregate_errors(rows.iter().copied());
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].domain, "Geo/Trig");
        assert_eq!(p[0].dominant, "concept gap");
        assert_eq!(p[0].shares, [0, 67, 33, 0]);
        // Tie between misread and careless: first in CAUSES order wins.
        assert_eq!(p[1].dominant, "misread");
    }

    #[test]
    fn bluebook_spacing() {
        assert_eq!(bluebook_spacing_warning(&[d("2027-01-09"), d("2027-03-01")], 14), None);
        let w = bluebook_spacing_warning(&[d("2027-02-01"), d("2027-01-09"), d("2027-01-20")], 14).unwrap();
        assert_eq!((w.earlier.as_str(), w.later.as_str(), w.gap), ("2027-01-09", "2027-01-20", 11));
        assert!(bluebook_spacing_warning(&[d("2027-01-01"), d("2027-01-15")], 14).is_some());
    }

    #[test]
    fn completion() {
        assert_eq!(day_completion(&[]), 0.0);
        assert_eq!(day_completion(&[true, false, true, true]), 0.75);
    }

    #[test]
    fn weekly_rollup() {
        let entries = vec![
            (d("2026-10-05"), SatSection::Math, 40),
            (d("2026-10-06"), SatSection::Rw, 10),
            (d("2026-10-06"), SatSection::Math, -10),
            (d("2026-09-30"), SatSection::Math, 1),
            (d("2026-08-01"), SatSection::Math, 99),
        ];
        let v = weekly_volume(&entries, d("2026-10-06"), 2);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].week, "2026-W40");
        assert_eq!(v[0].total, 1);
        assert_eq!((v[1].math, v[1].rw, v[1].total), (30, 10, 40));
        assert_eq!(window_start(d("2026-10-06"), 2), d("2026-09-23"));
    }
}
