//! Tauri commands (`workouts_*`): check arguments, then call `log`, `program`,
//! `view`, `calc` (pure) or `repo` (SQL).

pub mod body;
pub mod data;
pub mod day;
pub mod diet;
pub mod manage;
pub mod program;
pub mod rotation;
pub mod stats;

pub(crate) use super::validate::{day, key, number, text};
