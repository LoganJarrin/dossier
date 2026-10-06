//! integrations module: Google Calendar + Gmail (multiple accounts), iCal
//! subscriptions, Cal.com bookings, a neutral AI-news briefing, and App Store
//! Connect status for the owner's apps. Owns tables prefixed
//! `integrations_` (migrations named `integrations_NNN_*`) and commands named
//! `integrations_*`. See docs/ARCHITECTURE.md.

pub mod accounts;
pub mod appstore;
pub mod calcom;
pub mod calendars;
pub mod commands;
pub mod commands_ics;
pub mod commands_news;
pub mod digest;
pub mod digests;
pub mod google;
pub mod ics;
pub mod mail;
pub mod news;
pub mod scheduler;
pub mod school;
pub mod search;
mod schema;
pub mod sync;

pub use schema::MIGRATIONS;

/// Start the background loops: the scheduler's syncs and the App Store check.
pub fn setup(app: &tauri::AppHandle) {
    scheduler::setup(app);
    appstore::engine::start(app);
}
