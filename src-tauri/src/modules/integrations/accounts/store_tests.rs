//! Unit tests for `accounts/store.rs`.

use super::*;
use crate::core::db::Db;

fn db() -> Db {
    crate::modules::test_db()
}

fn account(c: &Connection, email: &str) -> GoogleAccount {
    get_account(c, email).unwrap().unwrap()
}

/// A job start time after any sign-in in these tests.
const NOW: &str = "9999-01-01T00:00:00.000Z";

#[test]
fn a_network_error_never_hides_a_needed_reconnect() {
    db().with(|c| {
        upsert_account(c, "a@x.com", "#111111")?;
        record_account_failure(c, "a@x.com", AccountJob::Calendar, "Google no longer accepts the saved sign-in", true, NOW)?;
        record_account_failure(c, "a@x.com", AccountJob::Mail, "Google sign-in is unreachable", false, NOW)?;
        let a = account(c, "a@x.com");
        assert!(a.needs_reauth, "a later network error must not clear the reconnect prompt");
        assert!(a.last_error.as_deref().unwrap().starts_with("Calendar: "), "the reconnect reason stays visible");
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_sync_that_started_before_reconnecting_is_ignored() {
    db().with(|c| {
        upsert_account(c, "a@x.com", "#111111")?;
        record_account_failure(c, "a@x.com", AccountJob::Mail, "Google no longer accepts the saved sign-in", true, "2000-01-01T00:00:00.000Z")?;
        let a = account(c, "a@x.com");
        assert!(!a.needs_reauth && a.last_error.is_none());
        Ok(())
    })
    .unwrap();
}

#[test]
fn transient_failures_keep_the_account_and_do_not_demand_reauth() {
    db().with(|c| {
        upsert_account(c, "a@x.com", "#111111")?;
        record_account_failure(c, "a@x.com", AccountJob::Calendar, "Google is unreachable", false, NOW)?;
        let a = account(c, "a@x.com");
        assert_eq!(a.last_error.as_deref(), Some("Calendar: Google is unreachable"));
        assert!(!a.needs_reauth);
        assert_eq!(list_accounts(c)?.len(), 1, "a failure must never delete the account");
        Ok(())
    })
    .unwrap();
}

#[test]
fn rejected_token_marks_needs_reauth_and_success_clears_it() {
    db().with(|c| {
        upsert_account(c, "a@x.com", "#111111")?;
        record_account_failure(c, "a@x.com", AccountJob::Mail, "Google no longer accepts the saved sign-in", true, NOW)?;
        let a = account(c, "a@x.com");
        assert!(a.needs_reauth);
        assert!(a.last_error.as_deref().unwrap().starts_with("Mail: "));
        // Any job that gets a token proves the sign-in works again.
        assert!(record_account_success_changed(c, "a@x.com", AccountJob::Calendar)?);
        let a = account(c, "a@x.com");
        assert!(!a.needs_reauth);
        assert_eq!(a.last_error, None);
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_job_success_only_clears_its_own_transient_error() {
    db().with(|c| {
        upsert_account(c, "a@x.com", "#111111")?;
        record_account_failure(c, "a@x.com", AccountJob::Mail, "Gmail API has not been used", false, NOW)?;
        assert!(!record_account_success_changed(c, "a@x.com", AccountJob::Calendar)?);
        assert_eq!(account(c, "a@x.com").last_error.as_deref(), Some("Mail: Gmail API has not been used"));
        assert!(record_account_success_changed(c, "a@x.com", AccountJob::Mail)?);
        assert_eq!(account(c, "a@x.com").last_error, None);
        Ok(())
    })
    .unwrap();
}

#[test]
fn reconnecting_resets_error_state_and_keeps_flags() {
    db().with(|c| {
        upsert_account(c, "a@x.com", "#111111")?;
        update_account(c, "a@x.com", &AccountPatch { color: None, calendar_enabled: Some(false), mail_enabled: None, mail_ai_enabled: None })?;
        record_account_failure(c, "a@x.com", AccountJob::Calendar, "x", true, NOW)?;
        upsert_account(c, "a@x.com", "#222222")?;
        let a = account(c, "a@x.com");
        assert!(!a.needs_reauth);
        assert_eq!(a.last_error, None);
        assert!(!a.calendar_enabled, "user flags survive a reconnect");
        assert_eq!(a.color, "#111111", "colour survives a reconnect");
        Ok(())
    })
    .unwrap();
}

#[test]
fn failure_text_is_prefixed_and_capped() {
    assert_eq!(failure_text(AccountJob::Calendar, "  boom "), "Calendar: boom");
    let long = failure_text(AccountJob::Mail, &"é".repeat(1000));
    assert!(long.chars().count() <= "Mail: ".len() + MAX_ERROR_CHARS + 1);
}

#[test]
fn deleting_an_account_removes_its_calendars_mail_and_dismissals() {
    use crate::modules::integrations::calendars::{self, CalendarMeta};
    use crate::modules::integrations::mail::{messages, model::MailRow, store as mail_store};
    db().with(|c| {
        upsert_account(c, "a@x.com", "#111111")?;
        upsert_account(c, "b@x.com", "#222222")?;
        let cal = CalendarMeta { id: "p".into(), name: "Main".into(), color: None, primary: true, selected: true };
        calendars::store::upsert_google_changed(c, "a@x.com", &[cal])?;
        let m = MailRow { id: "m1".into(), account: "a@x.com".into(), thread_id: "t1".into(), ..Default::default() };
        messages::replace_mail_diff(c, "a@x.com", &[m])?;
        mail_store::dismiss(c, "a@x.com", &["m1".into()])?;
        mail_store::dismiss(c, "b@x.com", &["m2".into()])?;
        delete_account(c, "a@x.com")?;
        assert!(calendars::store::list_calendars(c)?.is_empty());
        assert!(messages::list_mail(c)?.is_empty());
        let left: Vec<(String, String)> = mail_store::dismissed(c)?.into_iter().collect();
        assert_eq!(left, vec![("b@x.com".to_string(), "m2".to_string())], "other accounts' dismissals stay");
        assert!(get_account(c, "a@x.com")?.is_none());
        Ok(())
    })
    .unwrap();
}
