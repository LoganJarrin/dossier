//! Google accounts: connect (reconnecting is a connect with the account as
//! the login hint), disconnect, and access tokens for every module that calls
//! Google. Any token failure that only a fresh sign-in can fix is recorded on
//! the account (`needs_reauth`), whoever asked for the token. Disconnecting
//! deletes integrations' own rows and runs the `hooks` other modules
//! registered for theirs.

pub mod hooks;
pub mod store;

pub use store::{AccountJob, AccountPatch, GoogleAccount};

use tauri::{AppHandle, Runtime};

use super::calendars;
use super::google::{connect as consent, drive, oauth, scopes, tokens};
use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::secrets;
use crate::core::time::now_rfc3339;

/// Sign in through the browser, keep the refresh token in the keychain and
/// add (or refresh) the account row.
pub async fn connect<R: Runtime>(app: &AppHandle<R>, db: &Db, login_hint: Option<String>, open_browser: bool) -> AppResult<GoogleAccount> {
    let signed = consent::sign_in(app, login_hint, open_browser).await?;
    let (name, refresh) = (oauth::refresh_secret_name(&signed.email), signed.refresh_token);
    tokio::task::spawn_blocking(move || secrets::set(&name, &refresh)).await??;
    tokens::remember(&signed.email, signed.access_token, signed.expires_in);
    let (e, granted) = (signed.email, signed.scope);
    db.call(move |c| {
        let n = store::list_accounts(c)?.len();
        store::upsert_account(c, &e, calendars::color_for(n))?;
        scopes::set_granted(c, &e, granted.as_deref())?;
        store::get_account(c, &e)?.ok_or_else(|| AppError::not_found("account"))
    })
    .await
}

/// Revoke at Google (best effort), drop the keychain entry and every row
/// keyed by the account, here and in the modules that registered a hook.
pub async fn disconnect(db: &Db, email: &str) -> AppResult<()> {
    let name = oauth::refresh_secret_name(email);
    let n2 = name.clone();
    let refresh = tokio::task::spawn_blocking(move || secrets::get(&n2)).await??;
    if let Some(token) = refresh {
        oauth::revoke(&token).await;
    }
    // Local data first, so a keychain failure can't leave the account listed
    // with a token Google has already revoked.
    tokens::forget(email);
    let e = email.to_string();
    db.call(move |c| {
        store::delete_account(c, &e)?;
        hooks::fire_removed(c, &e);
        Ok(())
    })
    .await?;
    if let Err(e) = tokio::task::spawn_blocking(move || secrets::delete(&name)).await? {
        log::warn!("google: the account is removed, but its sign-in stays in the keychain: {e}");
    }
    Ok(())
}

/// A valid access token for `email`. A rejected or missing sign-in is
/// recorded on the account before the error is returned.
pub async fn token(db: &Db, email: &str) -> AppResult<String> {
    let started = now_rfc3339();
    let res = tokens::access_token(email).await;
    if let Err(err) = &res {
        if err.needs_reauth() {
            let (e, msg) = (email.to_string(), err.to_string());
            db.call(move |c| store::record_account_failure(c, &e, AccountJob::SignIn, &msg, true, &started)).await?;
        }
    }
    res
}

/// A token that may write Dossier's backups to Drive. Errors read as advice
/// to reconnect for Drive when that is what would fix them.
pub async fn drive_token(db: &Db, email: &str) -> AppResult<String> {
    let token = token(db, email)
        .await
        .map_err(|e| if e.needs_reauth() { AppError::Reauth(drive::RECONNECT_FOR_DRIVE.into()) } else { e })?;
    if !drive::token_allows_drive(&token).await? {
        return Err(AppError::External(drive::RECONNECT_FOR_DRIVE.into()));
    }
    Ok(token)
}

/// Write a background job's outcome onto the account row. Failures only ever
/// set `last_error` (and `needs_reauth` when Google rejected the sign-in);
/// nothing here deletes an account or its keychain entry. Says whether a
/// success cleared the account's error (a failure is reported as an error by
/// the sync itself).
pub async fn record_outcome_changed<T>(db: &Db, email: &str, job: AccountJob, started: String, res: &AppResult<T>) -> AppResult<bool> {
    let e = email.to_string();
    match res {
        Ok(_) => db.call(move |c| store::record_account_success_changed(c, &e, job)).await,
        Err(err) => {
            let (msg, reauth) = (err.to_string(), err.needs_reauth());
            db.call(move |c| store::record_account_failure(c, &e, job, &msg, reauth, &started)).await.map(|_| true)
        }
    }
}
