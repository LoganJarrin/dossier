use super::*;
use crate::modules::workouts::calc::body::*;
use crate::modules::workouts::calc::diet::*;
use crate::modules::workouts::model::{FoodEntry, MealState};

#[test]
fn carry_forward_weight() {
    let d = with_weights(dataset(vec![]), &[("2026-09-01", 70.0), ("2026-09-08", 70.6)]);
    assert_eq!(weight_on_date(&d, "2026-08-31"), None);
    assert_eq!(weight_on_date(&d, "2026-09-05"), Some(70.0));
    assert_eq!(weight_since_date(&d, "2026-09-05").as_deref(), Some("2026-09-01"));
    assert_eq!(weight_on_date(&d, "2026-09-30"), Some(70.6));
}

#[test]
fn legacy_trend_first_to_last() {
    let d = with_weights(dataset(vec![]), &[("2026-09-01", 70.0), ("2026-09-15", 71.0)]);
    let t = weight_trend(&d);
    approx(t.rate_per_week.unwrap(), 0.5);
    approx(t.total_change.unwrap(), 1.0);
    let one = with_weights(dataset(vec![]), &[("2026-09-01", 70.0)]);
    let t = weight_trend(&one);
    assert_eq!((t.rate_per_week, t.total_change), (None, Some(0.0)));
    assert_eq!(weight_trend(&dataset(vec![])).latest, None);
}

#[test]
fn feedback_copy() {
    assert_eq!(weight_feedback(None, 0.35), "Log a few days to get a trend.");
    assert_eq!(weight_feedback(Some(0.61), 0.35), "Gaining fast — pull half a cup of rice.");
    assert_eq!(weight_feedback(Some(0.1), 0.35), "Stalling — add the rice back or a banana.");
    assert_eq!(weight_feedback(Some(0.35), 0.35), "Dialed. Hold the line.");
}

#[test]
fn fitted_rate_and_ema() {
    let d = with_weights(
        dataset(vec![]),
        &[("2026-08-01", 60.0), ("2026-09-10", 70.0), ("2026-09-17", 70.7), ("2026-09-24", 71.4)],
    );
    // the August entry is outside the 21-day window
    let f = fit(&d, "2026-09-24").unwrap();
    assert!((f.rate_per_week - 0.7).abs() < 1e-9);
    assert_eq!((f.from.as_str(), f.to.as_str()), ("2026-09-10", "2026-09-24"));
    assert!((f.kg_from - 70.0).abs() < 1e-9);
    assert!(fit(&d, "2026-09-12").is_none(), "too few points");
    let e = ema_series(&d);
    assert_eq!(e.len(), 4);
    assert_eq!(e[0].ema, 60.0);
    assert!(e[1].ema > 69.9 && e[1].ema < 70.0, "a long gap nearly resets the average");
}

#[test]
fn meal_totals_with_alt_skip_and_extras() {
    let d = dataset(vec![]);
    let mut l = DayLog::empty("2026-09-01");
    l.meals.insert("breakfast".into(), MealState::Eaten);
    let alt = FoodEntry { id: "lunch".into(), name: "Sushi".into(), protein: 30.0, calories: 500.0 };
    l.meals.insert("lunch".into(), MealState::Alt { alt });
    l.meals.insert("dinner".into(), MealState::Skipped);
    l.extras.push(FoodEntry { id: "f".into(), name: "Bar".into(), protein: 20.0, calories: 200.0 });
    let t = meal_totals(&d, &l);
    assert_eq!((t.calories, t.protein, t.eaten, t.extras), (1520.0, 92.0, 2, 1));
    let tg = diet_targets(&d.diets, "2026-09-01");
    assert_eq!((tg.calories, tg.protein), (2650.0, 157.0));
    // the first plan applies before its date and on old dates
    assert_eq!(diet_targets(&d.diets, "1999-01-01").protein, 135.0);
    assert_eq!(diet_targets(&d.diets, "2026-06-01").calories, 2600.0, "the snack counts");
    assert_eq!(diet_for_date(&d.diets, "2026-07-20")[2].protein, 10.0);
}
