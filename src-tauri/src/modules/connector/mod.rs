//! Claude connector publisher. Dossier copies a read-only snapshot of study
//! and calendar data (and nothing else) to the owner's private connector
//! deployment on Vercel, which serves it to claude.ai over MCP. Nothing
//! listens on this Mac: Dossier only POSTs to `<endpoint>/api/ingest` with a
//! bearer secret kept in the keychain. Off by default.
//!
//! Settings live in the core `settings` table; the one migration is the
//! change counter in `watch`.

pub mod calendar;
pub mod commands;
pub mod config;
pub mod engine;
pub mod format;
pub mod model;
pub mod push;
pub mod snapshot;
pub mod study;
pub mod watch;

pub use watch::MIGRATIONS;
