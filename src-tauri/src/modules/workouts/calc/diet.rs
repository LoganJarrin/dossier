//! Diet plan resolution and daily totals.

use serde::Serialize;

use crate::modules::workouts::model::{Dataset, DayLog, DietVersion, Meal, MealState};

/// Meals in effect on a date — latest version with from ≤ date, else the first.
pub fn diet_for_date<'a>(diets: &'a [DietVersion], date: &str) -> &'a [Meal] {
    let Some(first) = diets.first() else { return &[] };
    let mut meals = &first.meals;
    for v in diets {
        if v.from.as_str() <= date {
            meals = &v.meals;
        }
    }
    meals
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct Targets {
    pub calories: f64,
    pub protein: f64,
}

/// Daily targets = the sum of the plan's meals on that date.
pub fn diet_targets(diets: &[DietVersion], date: &str) -> Targets {
    diet_for_date(diets, date).iter().fold(Targets::default(), |t, m| Targets {
        calories: t.calories + m.calories,
        protein: t.protein + m.protein,
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct MealTotals {
    pub calories: f64,
    pub protein: f64,
    /// planned meals eaten (or replaced by an alternative)
    pub eaten: i64,
    /// number of off-plan foods
    pub extras: i64,
}

/// Calories + protein from eaten/alternative meals plus off-plan extras.
pub fn meal_totals(data: &Dataset, log: &DayLog) -> MealTotals {
    let mut t = MealTotals::default();
    for m in diet_for_date(&data.diets, &log.date) {
        match log.meals.get(&m.id) {
            Some(MealState::Skipped) | None => {}
            Some(MealState::Alt { alt }) => {
                t.calories += alt.calories;
                t.protein += alt.protein;
                t.eaten += 1;
            }
            Some(MealState::Eaten) => {
                t.calories += m.calories;
                t.protein += m.protein;
                t.eaten += 1;
            }
        }
    }
    for f in &log.extras {
        t.calories += f.calories;
        t.protein += f.protein;
    }
    t.extras = log.extras.len() as i64;
    t
}

/// Did the person log any food that day? (progress: eaten > 0 || extras > 0)
pub fn ate(t: &MealTotals) -> bool {
    t.eaten > 0 || t.extras > 0
}
