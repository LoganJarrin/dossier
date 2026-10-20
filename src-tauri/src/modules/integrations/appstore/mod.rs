//! App Store Connect status for the owner's apps: the newest App
//! Store version and builds per app, checked every 30 minutes with a team API
//! key, stored in `integrations_appstore_apps`, with notifications when a
//! state changes. Without a saved key nothing runs and Settings shows how to
//! create one.

pub mod api;
pub mod changes;
pub mod commands;
pub mod creds;
pub mod engine;
pub mod jwt;
pub mod model;
pub mod parse;
pub mod states;
pub mod store;
