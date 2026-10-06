//! The Google consent flow (browser + loopback), ending in a [`SignIn`];
//! `accounts` stores what it returns.
//!
//! The consent page can be opened in the default browser, or handed to the UI
//! as a link to paste into any other browser on this Mac (the redirect goes to
//! 127.0.0.1, so it only completes here). Either way one sign-in waits at a
//! time, and `cancel` ends a wait early so a stale one never blocks the next.

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Runtime};
use tauri_specta::Event as _;
use tauri_plugin_opener::OpenerExt;
use tokio::net::TcpListener;
use tokio::sync::oneshot;

use super::oauth;
use crate::core::error::{AppError, AppResult};

static CONNECTING: AtomicBool = AtomicBool::new(false);
/// Fires to end the sign-in that is waiting for Google's redirect.
static CANCEL: Mutex<Option<oneshot::Sender<()>>> = Mutex::new(None);

/// Error message of a sign-in the user cancelled; the UI stays quiet on it.
pub const CANCELLED: &str = "Google sign-in was cancelled.";

/// The consent link, sent when the UI asked to open it elsewhere. The URL
/// holds only the client ID, redirect, scopes, state and PKCE challenge;
/// nothing in it is secret.
#[derive(Clone, Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "integrations://google-connect-link")]
#[serde(rename_all = "camelCase")]
pub struct ConnectLink {
    pub url: String,
    pub expires_in_secs: u64,
}

/// What a finished consent hands back.
pub struct SignIn {
    pub email: String,
    pub refresh_token: String,
    pub access_token: String,
    pub expires_in: Option<i64>,
    /// Space-separated scopes Google granted.
    pub scope: Option<String>,
}

fn cancel_slot() -> std::sync::MutexGuard<'static, Option<oneshot::Sender<()>>> {
    CANCEL.lock().unwrap_or_else(|p| p.into_inner())
}

struct Guard;
impl Drop for Guard {
    fn drop(&mut self) {
        cancel_slot().take();
        CONNECTING.store(false, Ordering::SeqCst);
    }
}

/// Whether a sign-in is waiting for Google right now (any window started it).
pub fn waiting() -> bool {
    CONNECTING.load(Ordering::SeqCst)
}

/// End the sign-in that is waiting for Google, if any. True when one was waiting.
pub fn cancel() -> bool {
    match cancel_slot().take() {
        Some(tx) => tx.send(()).is_ok(),
        None => false,
    }
}

/// Wait for `wait` to finish, giving up on `timeout` or when `cancel` fires.
pub async fn wait_or_cancel<F>(wait: F, cancel: oneshot::Receiver<()>, timeout: Duration) -> AppResult<String>
where
    F: Future<Output = AppResult<String>>,
{
    tokio::select! {
        res = tokio::time::timeout(timeout, wait) => res.map_err(|_| {
            AppError::External(format!("Google sign-in timed out after {} minutes.", timeout.as_secs() / 60))
        })?,
        // A dropped sender means the flow is being torn down; treat it as cancelled too.
        _ = cancel => Err(AppError::External(CANCELLED.into())),
    }
}

/// Run the full consent flow. With `open_browser` false the consent link is
/// emitted as [`ConnectLink`] instead of opening the default browser.
pub async fn sign_in<R: Runtime>(app: &AppHandle<R>, login_hint: Option<String>, open_browser: bool) -> AppResult<SignIn> {
    if CONNECTING.swap(true, Ordering::SeqCst) {
        return Err(AppError::Conflict(
            "A Google sign-in is already waiting. Finish it, or cancel it in Settings, first.".into(),
        ));
    }
    let _guard = Guard;
    let (cancel_tx, cancel_rx) = oneshot::channel();
    *cancel_slot() = Some(cancel_tx);

    let creds = tokio::task::spawn_blocking(oauth::load_creds).await??;
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let redirect = oauth::redirect_uri(listener.local_addr()?.port());
    let req = oauth::build_auth_url(&creds.id, &redirect, login_hint.as_deref())?;
    if open_browser {
        app.opener()
            .open_url(req.url.clone(), None::<&str>)
            .map_err(|e| AppError::External(format!("could not open the browser: {e}")))?;
    } else {
        let link = ConnectLink { url: req.url.clone(), expires_in_secs: oauth::LOGIN_TIMEOUT.as_secs() };
        link.emit(app)
            .map_err(|e| AppError::Internal(format!("could not show the sign-in link: {e}")))?;
    }

    let code = wait_or_cancel(oauth::wait_for_code(listener, &req.state), cancel_rx, oauth::LOGIN_TIMEOUT).await?;

    let form = oauth::code_form(&creds, &code, req.verifier.secret(), &redirect);
    let tok = oauth::post_token(&form).await?;
    let refresh_token = tok.refresh_token.clone().ok_or_else(|| {
        AppError::External(
            "Google did not return a refresh token. Remove Dossier under your Google account's \
             third-party access, then connect again."
                .into(),
        )
    })?;
    let email = oauth::fetch_email(&tok.access_token).await?;
    Ok(SignIn { email, refresh_token, access_token: tok.access_token, expires_in: tok.expires_in, scope: tok.scope })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rt() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
    }

    fn message(e: AppError) -> String {
        match e {
            AppError::External(m) => m,
            other => panic!("unexpected error {other:?}"),
        }
    }

    #[test]
    fn wait_returns_the_code() {
        let (_tx, rx) = oneshot::channel();
        let got = rt().block_on(wait_or_cancel(async { Ok("c0de".to_string()) }, rx, Duration::from_secs(5)));
        assert_eq!(got.unwrap(), "c0de");
    }

    #[test]
    fn cancel_ends_the_wait() {
        let (tx, rx) = oneshot::channel();
        tx.send(()).unwrap();
        let pending = std::future::pending::<AppResult<String>>();
        let err = rt().block_on(wait_or_cancel(pending, rx, Duration::from_secs(60))).unwrap_err();
        assert_eq!(message(err), CANCELLED);
    }

    #[test]
    fn dropped_cancel_sender_counts_as_cancelled() {
        let (tx, rx) = oneshot::channel::<()>();
        drop(tx);
        let pending = std::future::pending::<AppResult<String>>();
        let err = rt().block_on(wait_or_cancel(pending, rx, Duration::from_secs(60))).unwrap_err();
        assert_eq!(message(err), CANCELLED);
    }

    #[test]
    fn wait_times_out() {
        let (_tx, rx) = oneshot::channel();
        let pending = std::future::pending::<AppResult<String>>();
        let err = rt().block_on(wait_or_cancel(pending, rx, Duration::from_millis(20))).unwrap_err();
        assert!(message(err).contains("timed out"));
    }

    #[test]
    fn cancel_without_a_wait_is_a_no_op() {
        // Nothing is connecting in unit tests, so the slot is empty.
        assert!(!cancel());
    }
}
