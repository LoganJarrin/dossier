//! Live Gmail reads that bypass the stored mail: the mail automations' quick
//! check and the body text their routing reads. Nothing here is stored.

use std::collections::HashSet;

use super::model::MailRow;
use crate::core::error::AppResult;
use crate::core::db::Db;
use crate::modules::integrations::accounts;
use crate::modules::integrations::google::gmail;

/// Mail matching a narrow Gmail search for one account, skipping ids in `skip`.
pub async fn fetch_matching(db: &Db, email: &str, query: &str, max: u32, skip: &HashSet<String>) -> AppResult<Vec<MailRow>> {
    let token = accounts::token(db, email).await?;
    let ids: Vec<String> = gmail::list_ids(&token, query, &max.clamp(1, 100).to_string())
        .await?
        .into_iter()
        .filter(|id| !skip.contains(id))
        .collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    gmail::fetch_rows(&token, email, &ids).await
}

pub async fn fetch_text(db: &Db, email: &str, id: &str) -> AppResult<String> {
    let token = accounts::token(db, email).await?;
    gmail::fetch_text(&token, id).await
}
