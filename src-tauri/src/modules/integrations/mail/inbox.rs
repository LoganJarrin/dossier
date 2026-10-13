//! The Mail page's data: the folder rail with unread counts and the
//! collapsed rows of every folder.

use std::collections::HashMap;

use rusqlite::Connection;
use serde::Serialize;

use super::classify::{children_of, BUILTIN, DEV, GITHUB, IMPORTANT, OTHER};
use super::group::{collapse, InboxRow};
use super::store::{self, CustomFolder};
use crate::core::error::AppResult;
use crate::modules::integrations::mail::model::MailRow;

/// GitHub mail that names no repository (account notices, digests).
pub const NO_REPO: &str = "Other activity";
/// Dev & services mail filed before services were named.
pub const NO_SERVICE: &str = "Other services";

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GroupCount {
    pub name: String,
    pub unread: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FolderDto {
    pub id: String,
    pub name: String,
    pub builtin: bool,
    /// Left out of "All" and shown collapsed in the rail (Promotions).
    pub hidden: bool,
    /// Undismissed messages in the folder, including its child folders.
    pub unread: usize,
    /// Sub-groups with counts (GitHub repositories, Dev services), largest first.
    pub groups: Vec<GroupCount>,
    /// The folder this one is nested in (GitHub → `dev`).
    pub parent: Option<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MailInbox {
    pub folders: Vec<FolderDto>,
    pub rows: Vec<InboxRow>,
}

fn group_counts(messages: &[&MailRow], fallback: &str) -> Vec<GroupCount> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for m in messages {
        *counts.entry(m.folder_group.as_deref().unwrap_or(fallback)).or_default() += 1;
    }
    let mut out: Vec<GroupCount> =
        counts.into_iter().map(|(name, unread)| GroupCount { name: name.to_string(), unread }).collect();
    out.sort_by(|a, b| b.unread.cmp(&a.unread).then_with(|| a.name.cmp(&b.name)));
    out
}

/// Assemble the inbox from undismissed messages (newest first). Mail filed
/// into a folder that no longer exists is shown under Other.
pub fn build(messages: Vec<MailRow>, custom: &[CustomFolder]) -> MailInbox {
    let known = |id: &str| BUILTIN.iter().any(|f| f.id == id) || custom.iter().any(|f| f.id == id);
    let messages: Vec<MailRow> = messages
        .into_iter()
        .map(|mut m| {
            if !known(&m.folder) {
                m.folder = OTHER.to_string();
                m.folder_group = None;
            }
            m
        })
        .collect();
    let in_folder = |id: &str| messages.iter().filter(|m| m.folder == id).collect::<Vec<_>>();

    let mut folders = Vec::with_capacity(BUILTIN.len() + custom.len());
    for f in &BUILTIN {
        let mine = in_folder(f.id);
        let groups = match f.id {
            GITHUB => group_counts(&mine, NO_REPO),
            DEV => group_counts(&mine, NO_SERVICE),
            _ => Vec::new(),
        };
        let nested: usize = children_of(f.id).iter().map(|c| in_folder(c).len()).sum();
        folders.push(FolderDto {
            id: f.id.into(),
            name: f.name.into(),
            builtin: true,
            hidden: f.hidden,
            unread: mine.len() + nested,
            groups,
            parent: f.parent.map(str::to_string),
        });
        if f.id == IMPORTANT {
            for c in custom {
                folders.push(FolderDto {
                    id: c.id.clone(),
                    name: c.name.clone(),
                    builtin: false,
                    hidden: false,
                    unread: in_folder(&c.id).len(),
                    groups: Vec::new(),
                    parent: None,
                });
            }
        }
    }
    MailInbox { folders, rows: collapse(&messages) }
}

pub fn load(c: &Connection) -> AppResult<MailInbox> {
    let messages = store::visible_mail(c)?;
    let custom = store::list_custom_folders(c)?;
    Ok(build(messages, &custom))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(id: &str, folder: &str, group: Option<&str>) -> MailRow {
        MailRow {
            id: id.into(),
            account: "me@x.com".into(),
            thread_id: format!("t{id}"),
            from_addr: format!("s{id}@x.com"),
            folder: folder.into(),
            folder_group: group.map(str::to_string),
            ..Default::default()
        }
    }

    #[test]
    fn rail_lists_builtins_with_custom_after_important() {
        let custom = [CustomFolder { id: "c_work".into(), name: "Work".into() }];
        let inbox = build(
            vec![
                m("1", "github", Some("a/b")),
                m("2", "github", Some("a/b")),
                m("3", "github", None),
                m("4", "c_work", None),
                m("5", "c_gone", None),
                m("6", "promotions", None),
            ],
            &custom,
        );
        let ids: Vec<&str> = inbox.folders.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids[..4], ["important", "c_work", "dev", "github"]);
        let gh = &inbox.folders[3];
        assert_eq!(gh.parent.as_deref(), Some("dev"));
        assert_eq!(gh.unread, 3);
        assert_eq!(gh.groups[0], GroupCount { name: "a/b".into(), unread: 2 });
        assert_eq!(gh.groups[1].name, NO_REPO);
        let other = inbox.folders.iter().find(|f| f.id == "other").unwrap();
        assert_eq!(other.unread, 1, "mail in a deleted folder shows under Other");
        assert!(inbox.folders.iter().find(|f| f.id == "promotions").unwrap().hidden);
        assert_eq!(inbox.rows.len(), 6);
        let dev = &inbox.folders[2];
        assert_eq!(dev.unread, 3, "GitHub mail rolls up into Dev & services");
        assert!(dev.groups.is_empty() && dev.parent.is_none());
    }

    #[test]
    fn dev_counts_its_services_and_github() {
        let inbox = build(
            vec![m("1", "dev", Some("Sentry")), m("2", "dev", Some("Sentry")), m("3", "dev", None), m("4", "github", Some("a/b"))],
            &[],
        );
        let dev = inbox.folders.iter().find(|f| f.id == "dev").unwrap();
        assert_eq!(dev.unread, 4);
        assert_eq!(dev.groups, vec![GroupCount { name: "Sentry".into(), unread: 2 }, GroupCount { name: NO_SERVICE.into(), unread: 1 }]);
    }
}
