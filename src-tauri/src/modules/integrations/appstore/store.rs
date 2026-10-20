//! `integrations_appstore_apps`: the latest snapshot per app.

use rusqlite::{params, Connection, OptionalExtension};

use super::model::AppSnapshot;
use crate::core::error::AppResult;

fn decode(json: &str) -> Option<AppSnapshot> {
    match serde_json::from_str(json) {
        Ok(s) => Some(s),
        Err(e) => {
            log::warn!("appstore: skipping an unreadable stored snapshot: {e}");
            None
        }
    }
}

/// Every stored snapshot, by app name.
pub fn list(c: &Connection) -> AppResult<Vec<AppSnapshot>> {
    let mut stmt = c.prepare("SELECT json FROM integrations_appstore_apps ORDER BY name COLLATE NOCASE")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for json in rows {
        out.extend(decode(&json?));
    }
    Ok(out)
}

pub fn get(c: &Connection, app_id: &str) -> AppResult<Option<AppSnapshot>> {
    let json: Option<String> = c
        .query_row("SELECT json FROM integrations_appstore_apps WHERE app_id = ?1", params![app_id], |r| r.get(0))
        .optional()?;
    Ok(json.as_deref().and_then(decode))
}

/// Replace the stored set with this check's snapshots (inside the caller's
/// transaction); apps the key can no longer see are dropped.
pub fn replace_rows(c: &Connection, snapshots: &[AppSnapshot]) -> AppResult<()> {
    c.execute("DELETE FROM integrations_appstore_apps", [])?;
    for s in snapshots {
        c.execute(
            "INSERT INTO integrations_appstore_apps (app_id, name, json, checked_at) VALUES (?1, ?2, ?3, ?4)",
            params![s.app.id, s.app.name, serde_json::to_string(s)?, s.checked_at],
        )?;
    }
    Ok(())
}

/// Queue notices to show (held during quiet hours).
pub fn queue_notices(c: &Connection, notices: &[super::changes::Notice]) -> AppResult<()> {
    let now = crate::core::time::now_rfc3339();
    for n in notices {
        c.execute(
            "INSERT INTO integrations_appstore_notices(title, body, created_at) VALUES (?1, ?2, ?3)",
            params![n.title, n.body, now],
        )?;
    }
    Ok(())
}

/// Notices not shown yet, oldest first: `(id, title, body)`.
pub fn pending_notices(c: &Connection) -> AppResult<Vec<(i64, String, String)>> {
    let mut st = c.prepare("SELECT id, title, body FROM integrations_appstore_notices WHERE delivered_at IS NULL ORDER BY id LIMIT 20")?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Mark notices shown, and drop shown ones older than the newest 100.
pub fn mark_delivered(c: &Connection, ids: &[i64]) -> AppResult<()> {
    let now = crate::core::time::now_rfc3339();
    for id in ids {
        c.execute("UPDATE integrations_appstore_notices SET delivered_at = ?2 WHERE id = ?1", params![id, now])?;
    }
    c.execute(
        "DELETE FROM integrations_appstore_notices WHERE delivered_at IS NOT NULL
           AND id NOT IN (SELECT id FROM integrations_appstore_notices ORDER BY id DESC LIMIT 100)",
        [],
    )?;
    Ok(())
}

/// When the newest stored snapshot was taken.
pub fn last_checked(c: &Connection) -> AppResult<Option<String>> {
    Ok(c.query_row("SELECT MAX(checked_at) FROM integrations_appstore_apps", [], |r| r.get(0))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    
    use crate::modules::integrations::appstore::model::AppInfo;
    

    fn snap(id: &str, name: &str, at: &str) -> AppSnapshot {
        AppSnapshot {
            app: AppInfo { id: id.into(), name: name.into(), ..Default::default() },
            checked_at: at.into(),
            ..Default::default()
        }
    }

    #[test]
    fn replace_list_and_get() {
        let db = crate::modules::test_db();
        db.with(|c| {
            assert!(list(c)?.is_empty());
            assert_eq!(last_checked(c)?, None);
            replace_rows(c, &[snap("2", "zeta", "2026-10-13T16:00:00Z"), snap("1", "NotesApp", "2026-10-13T16:00:01Z")])?;
            let names: Vec<String> = list(c)?.into_iter().map(|s| s.app.name).collect();
            assert_eq!(names, ["NotesApp", "zeta"]);
            assert_eq!(get(c, "1")?.unwrap().app.name, "NotesApp");
            assert_eq!(last_checked(c)?.as_deref(), Some("2026-10-13T16:00:01Z"));
            replace_rows(c, &[snap("1", "NotesApp", "2026-10-13T16:30:00Z")])?;
            assert!(get(c, "2")?.is_none(), "apps the key no longer sees are dropped");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn held_notices_wait_until_shown() {
        let db = crate::modules::test_db();
        db.with(|c| {
            let n = super::super::changes::Notice { title: "NotesApp".into(), body: "Rejected".into() };
            queue_notices(c, &[n])?;
            let waiting = pending_notices(c)?;
            assert_eq!(waiting.len(), 1, "a notice found during quiet hours is kept");
            assert_eq!(pending_notices(c)?.len(), 1, "and still there on the next tick");
            mark_delivered(c, &[waiting[0].0])?;
            assert!(pending_notices(c)?.is_empty());
            Ok(())
        })
        .unwrap();
    }
}
