//! Scheduled prompts: per-repository prompts that run on a schedule (every
//! day, weekdays or Mondays at a local time, or every N hours), either as a
//! new thread each time or as a follow-up in one continuing thread. The
//! continuing thread is a standing thread (`inbox::Kind::Schedule`), so
//! auto-settle and worktree cleanup leave it alone like the mail, CI and
//! Dependabot threads.
//!
//! Layout: `spec` (pure: the typed schedule, next due time across DST, the
//! missed-run rule), `model`, `store` (migration `agents_031_scheduled_prompts`),
//! `service` (create, edit, enable, delete), `engine` (the job that sleeps
//! until the next due time and delivers through `agents::inbox`) and
//! `commands`.
//!
//! A run missed while Dossier was closed or the Mac asleep fires once when
//! Dossier gets to it if it is less than 12 hours late; otherwise it is
//! skipped and the skip is noted on the schedule.

pub mod commands;
pub mod engine;
pub mod model;
pub mod service;
pub mod spec;
pub mod store;
#[cfg(test)]
mod spec_tests;
#[cfg(test)]
mod store_tests;

pub use engine::start;
