//! The mail message as Dossier keeps it: Gmail metadata plus the folder the
//! classifier filed it in.

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MailRow {
    pub id: String,
    pub account: String,
    pub thread_id: String,
    pub from_name: String,
    pub from_addr: String,
    pub subject: String,
    pub snippet: String,
    pub date: String,
    /// Has a List-Unsubscribe header.
    pub is_newsletter: bool,
    pub labels: Vec<String>,
    /// The List-Id header, trimmed (GitHub: `owner/repo <repo.owner.github.com>`).
    pub list_id: Option<String>,
    /// The account's own address is in To or Cc.
    pub to_me: bool,
    /// `Precedence: bulk|list|junk` or `Auto-Submitted` other than `no`.
    pub bulk: bool,
    /// Folder id from `mail::classify` (empty until classified).
    pub folder: String,
    /// Sub-group inside the folder, e.g. `owner/repo` for GitHub.
    pub folder_group: Option<String>,
}
