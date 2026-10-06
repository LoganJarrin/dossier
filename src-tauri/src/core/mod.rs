//! Shared infrastructure.

pub mod app_id;
pub mod commands;
pub mod day;
pub mod db;
pub mod error;
pub mod http;
pub mod jobs;
pub mod llm;
pub mod llm_guard;
pub mod main_window;
pub mod notify;
pub mod personal;
pub mod proc;
pub mod net;
pub mod quiet;
pub mod search;
pub mod secrets;
pub mod settings;
pub mod text;
pub mod time;
pub mod validate;

use db::Migration;

pub const MIGRATIONS: &[Migration] = &[Migration {
    name: "core_001_settings",
    sql: "CREATE TABLE settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL,            -- JSON
            updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
          );",
}];

/// Everything commands need, managed by Tauri as `State<'_, AppState>`.
#[derive(Clone)]
pub struct AppState {
    pub db: db::Db,
}
