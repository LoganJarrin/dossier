//! A scheduled prompt's schedule as a small typed spec (never raw cron), and
//! the pure rules around it: validation, the next due instant in a time zone
//! (daylight-saving changes included), and what happens to a due time that
//! passed while Dossier was closed or the Mac was asleep.

use chrono::{DateTime, Datelike, Duration, LocalResult, NaiveDate, NaiveTime, TimeZone, Utc, Weekday};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

use crate::core::error::{AppError, AppResult};

pub const MINUTES_PER_DAY: u32 = 24 * 60;
pub const MAX_EVERY_HOURS: u32 = 24;
/// A due time missed by less than this fires once when Dossier gets to it;
/// an older one is skipped and noted.
pub const MISSED_GRACE: Duration = Duration::hours(12);
/// Daylight-saving gaps are at most this long (most are one hour).
const MAX_GAP: Duration = Duration::hours(3);
/// Walking forward through missed occurrences stops here; anything this far
/// behind is skipped anyway.
const MAX_CATCH_UP_STEPS: usize = 10_000;

/// When a scheduled prompt runs. Times are minutes after local midnight in
/// the owner's time zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScheduleSpec {
    /// Every day at `at`.
    Daily { at: u32 },
    /// Monday to Friday at `at`.
    Weekdays { at: u32 },
    /// Every Monday at `at`.
    Mondays { at: u32 },
    /// Every `hours` hours of elapsed time, counted from the previous due
    /// time (or from when the schedule was saved).
    EveryHours { hours: u32 },
}

impl ScheduleSpec {
    pub fn validate(&self) -> AppResult<()> {
        match *self {
            ScheduleSpec::Daily { at } | ScheduleSpec::Weekdays { at } | ScheduleSpec::Mondays { at } if at >= MINUTES_PER_DAY => {
                Err(AppError::invalid("the time of day must be between 12:00 AM and 11:59 PM"))
            }
            ScheduleSpec::EveryHours { hours } if hours == 0 || hours > MAX_EVERY_HOURS => {
                Err(AppError::invalid(format!("every N hours takes N from 1 to {MAX_EVERY_HOURS}")))
            }
            _ => Ok(()),
        }
    }

    fn time_of_day(&self) -> Option<NaiveTime> {
        match *self {
            ScheduleSpec::Daily { at } | ScheduleSpec::Weekdays { at } | ScheduleSpec::Mondays { at } => {
                NaiveTime::from_hms_opt(at / 60, at % 60, 0)
            }
            ScheduleSpec::EveryHours { .. } => None,
        }
    }

    fn runs_on(&self, day: NaiveDate) -> bool {
        match self {
            ScheduleSpec::Daily { .. } => true,
            ScheduleSpec::Weekdays { .. } => !matches!(day.weekday(), Weekday::Sat | Weekday::Sun),
            ScheduleSpec::Mondays { .. } => day.weekday() == Weekday::Mon,
            ScheduleSpec::EveryHours { .. } => true,
        }
    }
}

/// The instant a local wall time names. When the clock falls back and the
/// time happens twice, the first one; when it springs forward over the time,
/// the time shifted forward by the gap (2:30 AM becomes 3:30 AM).
fn resolve(tz: Tz, day: NaiveDate, time: NaiveTime) -> Option<DateTime<Utc>> {
    let naive = day.and_time(time);
    match tz.from_local_datetime(&naive) {
        LocalResult::Single(t) => Some(t.with_timezone(&Utc)),
        LocalResult::Ambiguous(first, _) => Some(first.with_timezone(&Utc)),
        LocalResult::None => tz.from_local_datetime(&(naive - MAX_GAP)).earliest().map(|t| t.with_timezone(&Utc) + MAX_GAP),
    }
}

/// The first due instant strictly after `after`. `anchor` is the previous due
/// time (or when the schedule was saved); only `EveryHours` uses it.
pub fn next_after(spec: ScheduleSpec, tz: Tz, after: DateTime<Utc>, anchor: DateTime<Utc>) -> DateTime<Utc> {
    if let ScheduleSpec::EveryHours { hours } = spec {
        let step = Duration::hours(i64::from(hours.clamp(1, MAX_EVERY_HOURS)));
        let behind = (after - anchor).num_seconds();
        let steps = if behind < 0 { 1 } else { behind / step.num_seconds() + 1 };
        return anchor + step * steps as i32;
    }
    let time = spec.time_of_day().unwrap_or(NaiveTime::MIN);
    let mut day = after.with_timezone(&tz).date_naive();
    // A week and a day always holds the next Monday, even across a gap.
    for _ in 0..9 {
        if spec.runs_on(day) {
            if let Some(t) = resolve(tz, day, time).filter(|t| *t > after) {
                return t;
            }
        }
        day = day.succ_opt().unwrap_or(day);
    }
    after + Duration::days(1)
}

/// What to do about a schedule's due time at `now`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatchUp {
    NotYet,
    /// Run once for the latest missed occurrence `due`, then wait for `next`.
    Fire { due: DateTime<Utc>, next: DateTime<Utc> },
    /// The latest missed occurrence `due` is 12 hours old or more: skip it.
    Skip { due: DateTime<Utc>, next: DateTime<Utc> },
}

/// The missed-run rule. However many occurrences passed since `due`, at
/// most one run happens: for the latest of them, if it is less than
/// 12 hours old.
pub fn catch_up(spec: ScheduleSpec, tz: Tz, due: DateTime<Utc>, now: DateTime<Utc>) -> CatchUp {
    if due > now {
        return CatchUp::NotYet;
    }
    let mut last = due;
    for _ in 0..MAX_CATCH_UP_STEPS {
        let n = next_after(spec, tz, last, last);
        if n > now {
            break;
        }
        last = n;
    }
    let next = next_after(spec, tz, now, last);
    if now - last < MISSED_GRACE { CatchUp::Fire { due: last, next } } else { CatchUp::Skip { due: last, next } }
}

/// Whether a delivery owed since `due` (it was deferred) may still go out.
pub fn still_owed(due: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    now - due < MISSED_GRACE
}

/// What one pass does with one enabled schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    /// Nothing due; store `next` when the due time needs correcting.
    Wait { next: Option<DateTime<Utc>> },
    /// Store `next`, drop any owed run (this one replaces it) and deliver.
    Fire { due: DateTime<Utc>, next: DateTime<Utc> },
    /// Store `next`, drop any owed run and note the skip.
    Skip { due: DateTime<Utc>, next: DateTime<Utc> },
    /// Offer the owed run again.
    Retry { due: DateTime<Utc> },
    /// The owed run is 12 hours old: drop it and note that.
    GiveUp { due: DateTime<Utc> },
}

/// One delivery per pass at most: a scheduled run that is due wins over a
/// deferred one being retried. `owed` is the deferred run's due time and
/// when to retry it. Day-based times are recomputed in `tz` so they follow
/// the owner to a new time zone.
pub fn decide(spec: ScheduleSpec, tz: Tz, next_run_at: Option<DateTime<Utc>>, owed: Option<(DateTime<Utc>, DateTime<Utc>)>, now: DateTime<Utc>) -> Plan {
    let Some(due) = next_run_at else {
        return Plan::Wait { next: Some(next_after(spec, tz, now, now)) };
    };
    match catch_up(spec, tz, due, now) {
        CatchUp::Fire { due, next } => Plan::Fire { due, next },
        CatchUp::Skip { due, next } => Plan::Skip { due, next },
        CatchUp::NotYet => match owed {
            Some((owed_due, retry)) if retry <= now => {
                if still_owed(owed_due, now) { Plan::Retry { due: owed_due } } else { Plan::GiveUp { due: owed_due } }
            }
            _ if matches!(spec, ScheduleSpec::EveryHours { .. }) => Plan::Wait { next: None },
            _ => {
                let fresh = next_after(spec, tz, now, now);
                Plan::Wait { next: (fresh != due).then_some(fresh) }
            }
        },
    }
}

/// "Sat, Nov 28 at 9:00 AM" in `tz`, for notes.
pub fn local_label(t: DateTime<Utc>, tz: Tz) -> String {
    t.with_timezone(&tz).format("%a, %b %-d at %-I:%M %p").to_string()
}
