//! Google (multiple accounts): OAuth, Calendar and Gmail, plus writes to
//! calendars Dossier created itself and Drive (backups only).

pub mod calendar;
pub mod calendar_write;
pub mod connect;
pub mod drive;
pub mod gmail;
pub mod gmail_message;
pub mod oauth;
pub mod scopes;
pub mod tokens;
