//! progress → Dossier importer. Both sources (backup JSON file, Neon) parse the
//! same AppData shape and funnel into one writer.

pub mod alias;
pub mod apply;
pub mod neon;
pub mod parse;

use rusqlite::Connection;
use serde_json::Value;

use crate::core::error::{AppError, AppResult};
use apply::{ImportReport, Mode};

/// Parse, fold ALIAS ids, and write. `source` is "json" or "neon".
pub fn import_value(conn: &mut Connection, v: &Value, mode: Mode, source: &str) -> AppResult<ImportReport> {
    let mut imported = parse::parse_app_data(v).map_err(AppError::Invalid)?;
    alias::fold_aliases(&mut imported);
    apply::apply(conn, &imported, mode, source)
}

#[cfg(test)]
mod tests;
