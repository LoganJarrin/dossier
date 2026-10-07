//! The diet plans from the personal config (`[[workouts.diet_versions]]`).

use crate::core::personal::Workouts;
use crate::modules::workouts::model::{DietVersion, Meal};

pub fn diet_versions(w: &Workouts) -> Vec<DietVersion> {
    w.diet_versions
        .iter()
        .map(|v| DietVersion {
            from: v.from.clone(),
            label: v.label.clone(),
            meals: v
                .meals
                .iter()
                .map(|m| Meal {
                    id: m.id.clone(),
                    name: m.name.clone(),
                    time: m.time.clone(),
                    components: m.components.clone(),
                    calories: m.calories,
                    protein: m.protein,
                    snack: m.snack,
                })
                .collect(),
        })
        .collect()
}
