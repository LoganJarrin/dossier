//! Numeric plan constants. The SAT targets and pace come from the personal
//! config's `[study.sat]`; the named lists live in `vocab.rs`.

use crate::core::personal::{self, SatPlan};

/// Questions to answer, weekly pace and practice-test spacing.
pub fn sat_plan() -> &'static SatPlan {
    &personal::get().study.sat
}

pub const SECTION_SCORE_MIN: i64 = 200;
pub const SECTION_SCORE_MAX: i64 = 800;
pub const ERROR_LOG_ROWS: usize = 30;

pub const DIRECTION_STRIP_DAYS: i64 = 7;
pub const UPCOMING_WINDOW_DAYS: i64 = 14;
pub const REVIEW_HISTORY_WEEKS: usize = 6;
pub const SHEET_HISTORY_WEEKS: usize = 6;

/// Milestone status cycles not started -> active -> done -> not started.
pub fn next_milestone_status(status: i64) -> i64 {
    match status {
        1 => 2,
        2 => 0,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn milestone_cycle_wraps() {
        assert_eq!(next_milestone_status(0), 1);
        assert_eq!(next_milestone_status(1), 2);
        assert_eq!(next_milestone_status(2), 0);
        assert_eq!(next_milestone_status(7), 1);
    }
}
