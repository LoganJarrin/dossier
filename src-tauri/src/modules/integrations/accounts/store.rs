//! SQLite access for Google accounts. Every function takes a connection so
//! it runs inside `Db::call`.

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

use crate::modules::integrations::{calendars, mail};
use crate::modules::integrations::google::scopes;
use crate::core::error::AppResult;

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GoogleAccount {
    pub email: String,
    pub color: String,
    pub calendar_enabled: bool,
    pub mail_enabled: bool,
    pub mail_ai_enabled: bool,
    pub last_error: Option<String>,
    /// Only a fresh sign-in can fix this account (refresh token rejected or missing).
    pub needs_reauth: bool,
    /// Scopes Google granted at the last sign-in (legacy accounts: the read-only set).
    pub granted_scopes: Vec<String>,
    /// Granted `calendar.app.created`, so Dossier may write study blocks to its own calendar.
    pub can_write_calendar: bool,
}

/// Which job is reporting on an account. `SignIn` is any other caller whose
/// token request Google refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountJob {
    Calendar,
    Mail,
    SignIn,
}

impl AccountJob {
    pub fn label(self) -> &'static str {
        match self {
            AccountJob::Calendar => "Calendar",
            AccountJob::Mail => "Mail",
            AccountJob::SignIn => "Sign-in",
        }
    }
}

/// Up to this many characters of an error are kept per account.
const MAX_ERROR_CHARS: usize = 300;

fn account_from_row(r: &Row) -> rusqlite::Result<GoogleAccount> {
    let granted = scopes::effective(r.get::<_, Option<String>>(7)?.as_deref());
    Ok(GoogleAccount {
        can_write_calendar: scopes::covers(&granted, scopes::CALENDAR_APP_CREATED),
        granted_scopes: granted,
        email: r.get(0)?,
        color: r.get(1)?,
        calendar_enabled: r.get(2)?,
        mail_enabled: r.get(3)?,
        mail_ai_enabled: r.get(4)?,
        last_error: r.get(5)?,
        needs_reauth: r.get(6)?,
    })
}

const ACCOUNT_COLS: &str =
    "email, color, calendar_enabled, mail_enabled, mail_ai_enabled, last_error, needs_reauth, granted_scopes";

pub fn list_accounts(c: &Connection) -> AppResult<Vec<GoogleAccount>> {
    let mut st = c.prepare(&format!("SELECT {ACCOUNT_COLS} FROM integrations_google_accounts ORDER BY created_at"))?;
    let rows = st.query_map([], account_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn get_account(c: &Connection, email: &str) -> AppResult<Option<GoogleAccount>> {
    let sql = format!("SELECT {ACCOUNT_COLS} FROM integrations_google_accounts WHERE email = ?1");
    Ok(c.query_row(&sql, [email], account_from_row).optional()?)
}

/// Insert a newly connected account, keeping flags if it already existed. A
/// successful sign-in clears any earlier error and reauth flag.
pub fn upsert_account(c: &Connection, email: &str, color: &str) -> AppResult<()> {
    c.execute(
        "INSERT INTO integrations_google_accounts(email, color, connected_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(email) DO UPDATE SET last_error = NULL, needs_reauth = 0, connected_at = excluded.connected_at",
        params![email, color, crate::core::time::now_rfc3339()],
    )?;
    Ok(())
}

/// Text stored for a failed job: "<Job>: <message>", capped in length.
pub fn failure_text(job: AccountJob, msg: &str) -> String {
    format!("{}: {}", job.label(), crate::core::text::truncate_chars(msg.trim(), MAX_ERROR_CHARS))
}

/// Record a job failure on an account. The account and its keychain entry are
/// never removed here; `needs_reauth` tells the UI to offer "Reconnect".
/// A failure never clears a reauth another job found (a network error proves
/// nothing about the sign-in), and its message doesn't replace the reauth one.
/// A job that started before the latest sign-in (`started`) is ignored.
pub fn record_account_failure(c: &Connection, email: &str, job: AccountJob, msg: &str, needs_reauth: bool, started: &str) -> AppResult<()> {
    c.execute(
        "UPDATE integrations_google_accounts SET
           last_error = CASE WHEN needs_reauth = 1 AND ?3 = 0 THEN last_error ELSE ?2 END,
           needs_reauth = MAX(needs_reauth, ?3)
         WHERE email = ?1 AND (connected_at IS NULL OR connected_at <= ?4)",
        params![email, failure_text(job, msg), needs_reauth, started],
    )?;
    Ok(())
}

/// Record a job success. A working token proves no sign-in is needed, so the
/// reauth flag always clears; the error text clears when it was this job's
/// (or a reauth message), and stays when another job wrote it. Says whether
/// it cleared an error (the account row is left alone when there was none).
pub fn record_account_success_changed(c: &Connection, email: &str, job: AccountJob) -> AppResult<bool> {
    let own = format!("{}: %", job.label());
    let n = c.execute(
        "UPDATE integrations_google_accounts SET
           last_error = CASE WHEN needs_reauth = 1 OR last_error LIKE ?2 THEN NULL ELSE last_error END,
           needs_reauth = 0
         WHERE email = ?1 AND (needs_reauth = 1 OR last_error LIKE ?2)",
        params![email, own],
    )?;
    Ok(n > 0)
}

pub struct AccountPatch {
    pub color: Option<String>,
    pub calendar_enabled: Option<bool>,
    pub mail_enabled: Option<bool>,
    pub mail_ai_enabled: Option<bool>,
}

pub fn update_account(c: &Connection, email: &str, p: &AccountPatch) -> AppResult<usize> {
    Ok(c.execute(
        "UPDATE integrations_google_accounts SET
           color = COALESCE(?2, color),
           calendar_enabled = COALESCE(?3, calendar_enabled),
           mail_enabled = COALESCE(?4, mail_enabled),
           mail_ai_enabled = COALESCE(?5, mail_ai_enabled)
         WHERE email = ?1",
        params![email, p.color, p.calendar_enabled, p.mail_enabled, p.mail_ai_enabled],
    )?)
}

pub fn delete_account(c: &mut Connection, email: &str) -> AppResult<()> {
    let tx = c.transaction()?;
    calendars::store::remove_google_account(&tx, email)?;
    mail::messages::remove_account(&tx, email)?;
    tx.execute("DELETE FROM integrations_google_accounts WHERE email = ?1", [email])?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
