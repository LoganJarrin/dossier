use super::*;
use crate::modules::workouts::calc::dates::{add_days, days_between, dow, pretty, week_start};
use crate::modules::workouts::calc::review::*;
use crate::modules::workouts::model::HabitStatus;
use crate::modules::workouts::model::LoadMode::{Bw, Weighted};
use crate::modules::workouts::model::MealState;

#[test]
fn date_helpers() {
    assert_eq!(dow("2026-10-06"), 2); // Tuesday
    assert_eq!(week_start("2026-10-06"), "2026-10-05");
    assert_eq!(week_start("2026-10-04"), "2026-09-28"); // Sunday belongs to the prior Monday
    assert_eq!(week_start("2026-09-28"), "2026-09-28");
    assert_eq!(add_days("2026-02-28", 1), "2026-03-01");
    assert_eq!(days_between("2026-09-28", "2026-10-04"), 6);
    assert_eq!(pretty("2026-06-18"), "Thu 18 Jun");
}

fn habit_day(date: &str, done: bool) -> DayLog {
    let mut l = DayLog::empty(date);
    let st = if done { HabitStatus::Done } else { HabitStatus::Skipped };
    l.habits.insert("creatine".into(), st);
    l
}

#[test]
fn streak_allows_unticked_today() {
    let d = with_logs(
        dataset(vec![]),
        vec![habit_day("2026-10-02", true), habit_day("2026-10-03", true), habit_day("2026-10-04", true)],
    );
    assert_eq!(habit_streak(&d, "creatine", "2026-10-05"), 3);
    assert_eq!(habit_streak(&d, "creatine", "2026-10-04"), 3);
    assert_eq!(habit_streak(&d, "creatine", "2026-10-06"), 0);
    let gap = with_logs(d, vec![habit_day("2026-10-01", false), habit_day("2026-09-30", true)]);
    assert_eq!(habit_streak(&gap, "creatine", "2026-10-04"), 3, "a skip breaks the streak");
}

/// Mon: bench (chest, 3 sets) + crunch (abs, bw 2 sets); Wed: squat (quads).
fn program() -> Vec<WorkoutDay> {
    let mut bench = ex("mon-bench", 3, 6, 8, Weighted);
    bench.muscle = Some("chest".into());
    let crunch = ex("mon-crunch", 2, 10, 15, Bw); // muscle from MUSCLE_BY_ID → abs
    let mut squat = ex("wed-squat", 3, 6, 8, Weighted);
    squat.muscle = Some("quads".into());
    vec![wd("mon", 1, vec![bench, crunch]), wd("wed", 3, vec![squat])]
}

fn week() -> Dataset {
    let mut mon = log("2026-09-28", &[
        ("mon-bench", vec![s(100.0, 8), s(100.0, 7), s(100.0, 6)]),
        ("mon-crunch", vec![reps(12), reps(12)]),
    ]);
    mon.meals.insert("breakfast".into(), MealState::Eaten);
    let mut sun = DayLog::empty("2026-10-04");
    sun.meals.insert("lunch".into(), MealState::Eaten);
    let d = with_logs(dataset(program()), vec![mon, sun]);
    with_weights(d, &[("2026-09-20", 70.0), ("2026-10-02", 70.46)])
}

#[test]
fn week_summary_matches_progress() {
    let d = week();
    let w = week_summary(&d, "2026-10-04");
    assert_eq!((w.sessions, w.scheduled), (1, 2));
    assert_eq!(w.volume, 2100.0);
    // (42 breakfast + 55 lunch) / 2 days with food = 48.5, rounded half up
    assert_eq!(w.avg_protein, 49.0);
    // carry-forward 70.0 on 09-28 → 70.46 on 10-04 → +0.5
    assert_eq!(w.weight_change, Some(0.5));
}

#[test]
fn muscle_sets_sorted_by_volume() {
    let m = weekly_muscle_sets(&week(), "2026-10-04");
    let pairs: Vec<(&str, i64)> = m.iter().map(|x| (x.muscle.as_str(), x.sets)).collect();
    assert_eq!(pairs, vec![("chest", 3), ("abs", 2)]);
}

#[test]
fn consistency_states_and_vacation() {
    let mut d = week();
    let mut vac = DayLog::empty("2026-10-05");
    vac.vacation = true;
    d.logs.insert(vac.date.clone(), vac);
    let cells = consistency(&d, "2026-09-28", "2026-10-07", "2026-10-06");
    use DayState::{Future, Missed, Rest, Trained, Vacation};
    let states: Vec<DayState> = cells.iter().map(|c| c.state).collect();
    assert_eq!(states, vec![Trained, Rest, Missed, Rest, Rest, Rest, Rest, Vacation, Rest, Future]);
    assert_eq!(sessions_logged(&d), 1);
}

#[test]
fn vacation_is_excused_from_the_week() {
    let mut d = week();
    let mut wed = DayLog::empty("2026-09-30");
    wed.vacation = true;
    d.logs.insert(wed.date.clone(), wed);
    let w = week_summary(&d, "2026-10-04");
    assert_eq!((w.sessions, w.scheduled), (1, 1));
}

#[test]
fn a_session_on_a_vacation_day_still_counts() {
    let mut d = week();
    // The only trained day of the week is also marked vacation.
    let trained_day = d.logs.keys().find(|k| k.as_str() >= "2026-09-28" && k.as_str() <= "2026-10-04").cloned().unwrap();
    d.logs.get_mut(&trained_day).unwrap().vacation = true;
    let w = week_summary(&d, "2026-10-04");
    assert_eq!(w.sessions, 1, "the week summary counts it");
    assert_eq!(weekly_volume(&d, "2026-10-04", 1)[0].sessions, 1, "as does the volume chart");
    let cells = consistency(&d, &trained_day, &trained_day, "2026-10-06");
    assert_eq!(cells[0].state, DayState::Trained);
}

#[test]
fn weekly_volume_buckets_by_monday() {
    let v = weekly_volume(&week(), "2026-10-04", 2);
    assert_eq!(v.len(), 2);
    assert_eq!((v[0].week.as_str(), v[0].volume), ("2026-09-21", 0.0));
    assert_eq!((v[1].week.as_str(), v[1].volume, v[1].sessions), ("2026-09-28", 2100.0, 1));
}

#[test]
fn history_activity() {
    let d = week();
    assert!(has_activity(&d, "2026-09-28"));
    assert!(has_activity(&d, "2026-10-04"), "ate a planned meal");
    assert!(!has_activity(&d, "2026-10-01"));
}

#[test]
fn days_before_training_since_are_not_missed() {
    let d = with_profile(week(), "2026-09-30", 0.35);
    let states: Vec<DayState> = consistency(&d, "2026-09-28", "2026-10-01", "2026-10-06").iter().map(|c| c.state).collect();
    assert_eq!(states, vec![DayState::Before, DayState::Before, DayState::Missed, DayState::Rest]);
}

#[test]
fn day_states_keep_their_wire_strings() {
    let all = [DayState::Trained, DayState::Rest, DayState::Missed, DayState::Future, DayState::Vacation, DayState::Before];
    assert_eq!(serde_json::to_value(all).unwrap(), serde_json::json!(["trained", "rest", "missed", "future", "vacation", "before"]));
}

#[test]
fn week_sessions_counts_the_calendar_week() {
    let d = week();
    assert_eq!(week_sessions(&d, "2026-10-01"), WeekSessions { done: 1, scheduled: 2 });
    // next week: nothing done yet, Monday and Wednesday scheduled
    assert_eq!(week_sessions(&d, "2026-10-05"), WeekSessions { done: 0, scheduled: 2 });
}
