//! Mail folders: every synced message is filed by a pure classifier
//! (`classify`), owner rules and custom folders live in SQLite (`store`), and
//! the Mail page reads collapsed rows per folder (`group`, `inbox`).
//! Dismissing hides mail in Dossier only; Gmail is read-only.

pub mod classify;
pub mod commands;
pub mod group;
pub mod hooks;
pub mod inbox;
pub mod messages;
pub mod model;
pub mod remote;
pub mod schema;
pub mod senders;
pub mod store;
