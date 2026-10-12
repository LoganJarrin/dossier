//! Which OAuth scopes each Google account actually granted. Recorded from the
//! token response at sign-in (`integrations_google_accounts.granted_scopes`);
//! accounts connected before that hold the original read-only set.

use rusqlite::{params, Connection, OptionalExtension};

use crate::core::error::AppResult;

pub const CALENDAR_READONLY: &str = "https://www.googleapis.com/auth/calendar.readonly";
pub const GMAIL_READONLY: &str = "https://www.googleapis.com/auth/gmail.readonly";
/// Create secondary calendars and manage events only on calendars Dossier created.
pub const CALENDAR_APP_CREATED: &str = "https://www.googleapis.com/auth/calendar.app.created";
/// Files Dossier itself creates in Drive (backups).
pub const DRIVE_FILE: &str = "https://www.googleapis.com/auth/drive.file";

/// What an account connected before scopes were recorded was asked for.
pub const LEGACY: [&str; 4] = ["openid", "email", CALENDAR_READONLY, GMAIL_READONLY];

/// Split Google's space-separated `scope` field, dropping blanks and repeats.
pub fn parse(scope: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in scope.split_whitespace() {
        if !out.iter().any(|x| x == s) {
            out.push(s.to_string());
        }
    }
    out
}

/// Scopes for a stored value: `None` is a legacy account.
pub fn effective(stored: Option<&str>) -> Vec<String> {
    match stored {
        Some(s) => parse(s),
        None => LEGACY.iter().map(|s| s.to_string()).collect(),
    }
}

/// Whether `granted` covers `scope`. Google reports `email` as
/// `https://www.googleapis.com/auth/userinfo.email`, so both spellings count.
pub fn covers(granted: &[String], scope: &str) -> bool {
    let alias = match scope {
        "email" => Some("https://www.googleapis.com/auth/userinfo.email"),
        "https://www.googleapis.com/auth/userinfo.email" => Some("email"),
        _ => None,
    };
    granted.iter().any(|g| g == scope || Some(g.as_str()) == alias)
}

/// Record what Google granted at sign-in. A token response without `scope`
/// leaves the stored value alone.
pub fn set_granted(c: &Connection, account: &str, scope: Option<&str>) -> AppResult<()> {
    let Some(scope) = scope else { return Ok(()) };
    let joined = parse(scope).join(" ");
    c.execute(
        "UPDATE integrations_google_accounts SET granted_scopes = ?2 WHERE email = ?1",
        params![account, joined],
    )?;
    Ok(())
}

/// The account's granted scopes; empty when the account is unknown.
pub fn granted(c: &Connection, account: &str) -> AppResult<Vec<String>> {
    let row: Option<Option<String>> = c
        .query_row(
            "SELECT granted_scopes FROM integrations_google_accounts WHERE email = ?1",
            [account],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match row {
        Some(stored) => effective(stored.as_deref()),
        None => Vec::new(),
    })
}

/// Whether `account` granted `scope`. False for an unknown account.
pub fn has_scope(c: &Connection, account: &str, scope: &str) -> AppResult<bool> {
    Ok(covers(&granted(c, account)?, scope))
}

#[cfg(test)]
mod tests {
    use super::*;
    
    use crate::modules::integrations::accounts::store as repo;

    #[test]
    fn parses_and_dedupes() {
        assert_eq!(parse("  openid  email openid "), vec!["openid", "email"]);
        assert!(parse("").is_empty());
    }

    #[test]
    fn email_alias_counts() {
        let g = parse("openid https://www.googleapis.com/auth/userinfo.email");
        assert!(covers(&g, "email"));
        assert!(!covers(&g, DRIVE_FILE));
    }

    #[test]
    fn legacy_accounts_hold_only_read_only_scopes() {
        let db = crate::modules::test_db();
        db.with(|c| {
            repo::upsert_account(c, "old@x.com", "#111111")?;
            assert!(has_scope(c, "old@x.com", CALENDAR_READONLY)?);
            assert!(!has_scope(c, "old@x.com", CALENDAR_APP_CREATED)?);
            assert!(!has_scope(c, "nobody@x.com", CALENDAR_READONLY)?);

            repo::upsert_account(c, "new@x.com", "#222222")?;
            set_granted(c, "new@x.com", Some(&format!("openid {CALENDAR_READONLY} {CALENDAR_APP_CREATED}")))?;
            assert!(has_scope(c, "new@x.com", CALENDAR_APP_CREATED)?);
            assert!(!has_scope(c, "new@x.com", DRIVE_FILE)?, "an unticked scope is not granted");
            // A response without `scope` keeps what was recorded.
            set_granted(c, "new@x.com", None)?;
            assert!(has_scope(c, "new@x.com", CALENDAR_APP_CREATED)?);
            Ok(())
        })
        .unwrap();
    }
}
