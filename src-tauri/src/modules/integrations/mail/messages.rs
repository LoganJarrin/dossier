//! SQLite access for synced mail messages (`integrations_mail`).

use rusqlite::{params, Connection, OptionalExtension};

use super::model::MailRow;
use crate::core::time::now_utc;
use crate::core::error::AppResult;

/// What a stored message shows: id, thread, labels (JSON), folder, group,
/// subject, snippet, date. `fetched_at` is left out (every sync rewrites it).
type Shown = (String, String, String, String, Option<String>, String, String, String);

fn folder_of(m: &MailRow) -> &str {
    if m.folder.is_empty() { "other" } else { m.folder.as_str() }
}

/// Whether `new` (later copies of an id replacing earlier ones, as the
/// INSERT OR REPLACE does) differs from the stored `old`.
pub fn mail_differs(mut old: Vec<Shown>, new: Vec<Shown>) -> bool {
    let latest: std::collections::BTreeMap<String, Shown> = new.into_iter().map(|m| (m.0.clone(), m)).collect();
    old.sort_by(|a, b| a.0.cmp(&b.0));
    old.len() != latest.len() || old.iter().zip(latest.values()).any(|(a, b)| a != b)
}

/// Replace an account's stored mail with the latest fetch. Rows should
/// already carry their folder (`mail::store::store_fetched_changed` does this).
/// Returns `None`, storing nothing, when the account was removed or had mail
/// turned off while the fetch was in flight, else whether a message came,
/// went or changed.
pub fn replace_mail_diff(c: &mut Connection, account: &str, rows: &[MailRow]) -> AppResult<Option<bool>> {
    let now = now_utc();
    let tx = c.transaction()?;
    let wanted: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM integrations_google_accounts WHERE email = ?1 AND mail_enabled = 1)",
        [account],
        |r| r.get(0),
    )?;
    if !wanted {
        return Ok(None);
    }
    let old: Vec<Shown> = {
        let mut st = tx.prepare(
            "SELECT id, thread_id, labels, folder, folder_group, subject, snippet, date FROM integrations_mail WHERE account = ?1",
        )?;
        let old = st
            .query_map([account], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        old
    };
    let mut new: Vec<Shown> = Vec::with_capacity(rows.len());
    for m in rows {
        let labels = serde_json::to_string(&m.labels)?;
        new.push((m.id.clone(), m.thread_id.clone(), labels, folder_of(m).to_string(), m.folder_group.clone(), m.subject.clone(), m.snippet.clone(), m.date.clone()));
    }
    let changed = mail_differs(old, new);
    tx.execute("DELETE FROM integrations_mail WHERE account = ?1", [account])?;
    {
        let mut st = tx.prepare(
            "INSERT OR REPLACE INTO integrations_mail(id, account, thread_id, from_name, from_addr, subject, snippet,
               date, is_newsletter, labels, fetched_at, list_id, to_me, bulk, folder, folder_group)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
        )?;
        for m in rows {
            let labels = serde_json::to_string(&m.labels)?;
            st.execute(params![
                m.id, account, m.thread_id, m.from_name, m.from_addr, m.subject, m.snippet, m.date,
                m.is_newsletter, labels, now, m.list_id, m.to_me, m.bulk, folder_of(m), m.folder_group
            ])?;
        }
    }
    tx.commit()?;
    Ok(Some(changed))
}

/// Forget a removed account's mail and dismissals.
pub fn remove_account(c: &Connection, account: &str) -> AppResult<()> {
    c.execute("DELETE FROM integrations_mail WHERE account = ?1", [account])?;
    c.execute("DELETE FROM integrations_mail_dismissed WHERE account = ?1", [account])?;
    Ok(())
}

const MAIL_COLS: &str = "m.id, m.account, m.thread_id, m.from_name, m.from_addr, m.subject, m.snippet, m.date,
    m.is_newsletter, m.labels, m.list_id, m.to_me, m.bulk, m.folder, m.folder_group";

/// Stored mail, newest first, for accounts that still have mail enabled.
pub fn list_mail(c: &Connection) -> AppResult<Vec<MailRow>> {
    let mut st = c.prepare(&format!(
        "SELECT {MAIL_COLS}
         FROM integrations_mail m JOIN integrations_google_accounts a ON a.email = m.account
         WHERE a.mail_enabled = 1 ORDER BY m.date DESC"
    ))?;
    let rows = st
        .query_map([], |r| {
            let labels: String = r.get(9)?;
            Ok(MailRow {
                id: r.get(0)?,
                account: r.get(1)?,
                thread_id: r.get(2)?,
                from_name: r.get(3)?,
                from_addr: r.get(4)?,
                subject: r.get(5)?,
                snippet: r.get(6)?,
                date: r.get(7)?,
                is_newsletter: r.get(8)?,
                labels: serde_json::from_str(&labels).unwrap_or_default(),
                list_id: r.get(10)?,
                to_me: r.get(11)?,
                bulk: r.get(12)?,
                folder: r.get(13)?,
                folder_group: r.get(14)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Write new folder placements: `(account, id, folder, group)`.
pub fn set_folders(c: &mut Connection, placements: &[(String, String, String, Option<String>)]) -> AppResult<()> {
    let tx = c.transaction()?;
    {
        let mut st =
            tx.prepare("UPDATE integrations_mail SET folder = ?3, folder_group = ?4 WHERE account = ?1 AND id = ?2")?;
        for (account, id, folder, group) in placements {
            st.execute(params![account, id, folder, group])?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// The message to open for a thread: its newest stored message, or else the
/// thread id itself (Gmail gives a thread the id of its first message), for
/// threads that have aged out of the synced window.
pub fn message_for_thread(c: &Connection, account: &str, thread_id: &str) -> AppResult<String> {
    let newest: Option<String> = c
        .query_row(
            "SELECT id FROM integrations_mail WHERE account = ?1 AND thread_id = ?2 ORDER BY date DESC LIMIT 1",
            params![account, thread_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(newest.unwrap_or_else(|| thread_id.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::Db;
    

    fn db() -> Db {
        crate::modules::test_db()
    }

    #[test]
    fn threads_resolve_to_their_newest_stored_message() {
        db().with(|c| {
            crate::modules::integrations::accounts::store::upsert_account(c, "a@x.com", "#111111")?;
            let msg = |id: &str, date: &str| MailRow {
                id: id.into(),
                account: "a@x.com".into(),
                thread_id: "t1".into(),
                date: date.into(),
                ..Default::default()
            };
            assert_eq!(replace_mail_diff(c, "a@x.com", &[msg("m1", "2026-10-06T09:00:00Z"), msg("m2", "2026-10-06T11:00:00Z")])?, Some(true));
            assert_eq!(message_for_thread(c, "a@x.com", "t1")?, "m2");
            assert_eq!(message_for_thread(c, "b@x.com", "t1")?, "t1", "another account's thread is not used");
            assert_eq!(message_for_thread(c, "a@x.com", "gone")?, "gone", "unknown threads fall back to the thread id");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn mail_is_replaced_per_account_and_hidden_when_disabled() {
        db().with(|c| {
            crate::modules::integrations::accounts::store::upsert_account(c, "a@x.com", "#111111")?;
            let row = MailRow {
                id: "m1".into(),
                account: "a@x.com".into(),
                thread_id: "t1".into(),
                from_name: "Jane".into(),
                from_addr: "jane@x.com".into(),
                subject: "Hi".into(),
                snippet: "Hello".into(),
                date: "2026-10-06T10:00:00Z".into(),
                is_newsletter: false,
                labels: vec!["INBOX".into()],
                list_id: Some("<web.acme.github.com>".into()),
                to_me: true,
                bulk: false,
                folder: "github".into(),
                folder_group: Some("acme/web".into()),
            };
            assert_eq!(replace_mail_diff(c, "a@x.com", &[row.clone()])?, Some(true));
            assert_eq!(replace_mail_diff(c, "a@x.com", &[row.clone()])?, Some(false), "the same fetch again changes nothing");
            assert_eq!(list_mail(c)?, vec![row.clone()]);
            let read = MailRow { labels: vec!["INBOX".into(), "STARRED".into()], ..row.clone() };
            assert_eq!(replace_mail_diff(c, "a@x.com", &[read])?, Some(true), "relabelled");
            assert_eq!(replace_mail_diff(c, "a@x.com", &[row.clone()])?, Some(true));
            assert_eq!(replace_mail_diff(c, "b@x.com", &[row.clone()])?, None, "unknown account");
            set_folders(c, &[("a@x.com".into(), "m1".into(), "other".into(), None)])?;
            let moved = list_mail(c)?;
            assert_eq!((moved[0].folder.as_str(), moved[0].folder_group.as_deref()), ("other", None));
            c.execute("UPDATE integrations_google_accounts SET mail_enabled = 0", [])?;
            assert!(list_mail(c)?.is_empty());
            Ok(())
        })
        .unwrap();
    }
}
