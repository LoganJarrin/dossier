//! `agents_mail_*` commands behind Settings → Mail automations and the Mail
//! page's "sent to" chips.

use rusqlite::Connection;
use tauri::State;

use super::model::{Rule, RuleInput, RuleThread, RuleView, SentMark, TestPreview};
use super::{preview, sentry_api, store};
use crate::core::error::AppResult;
use crate::core::AppState;
use crate::modules::agents::inbox::{self, Kind};
use crate::modules::agents::store as agents_store;

fn threads_of(c: &Connection, rule_id: i64) -> AppResult<Vec<RuleThread>> {
    let threads = inbox::threads_of(c, Kind::Mail, rule_id)?;
    Ok(threads
        .into_iter()
        .map(|t| RuleThread { repo_id: t.repo_id, repo_name: t.repo_name, thread_id: t.id, title: t.title, state: t.state, archived: t.archived })
        .collect())
}

fn view(c: &Connection, rule: Rule) -> AppResult<RuleView> {
    let repo_name = match rule.repo_id {
        Some(id) => Some(agents_store::get_repo(c, id)?.name),
        None => None,
    };
    let threads = threads_of(c, rule.id)?;
    let sent_week: i64 = c.query_row(
        "SELECT COUNT(*) FROM agents_mail_triggers
         WHERE rule_id = ?1 AND status = 'sent' AND created_at >= strftime('%Y-%m-%dT%H:%M:%fZ','now','-7 days')",
        [rule.id],
        |r| r.get(0),
    )?;
    Ok(RuleView { rule, repo_name, threads, sent_week })
}

pub fn list_views(c: &Connection) -> AppResult<Vec<RuleView>> {
    store::list_rules(c)?.into_iter().map(|r| view(c, r)).collect()
}

#[tauri::command]
#[specta::specta]
pub async fn agents_mail_rules_list(state: State<'_, AppState>) -> AppResult<Vec<RuleView>> {
    state.db.call(|c| list_views(c)).await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_mail_rule_save(state: State<'_, AppState>, input: RuleInput) -> AppResult<RuleView> {
    state
        .db
        .call(move |c| {
            let clean = store::validate(c, input)?;
            let id = store::save_rule(c, &clean)?;
            view(c, store::get_rule(c, id)?)
        })
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_mail_rule_set_enabled(state: State<'_, AppState>, id: i64, enabled: bool) -> AppResult<RuleView> {
    state
        .db
        .call(move |c| {
            store::set_enabled(c, id, enabled)?;
            view(c, store::get_rule(c, id)?)
        })
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn agents_mail_rule_delete(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    state.db.call(move |c| store::delete_rule(c, id)).await
}

/// Dry run: the message the rule would send for its newest matching email.
#[tauri::command]
#[specta::specta]
pub async fn agents_mail_rule_test(state: State<'_, AppState>, id: i64) -> AppResult<TestPreview> {
    preview::preview(&state.db, id).await
}

/// Settings' "Test token": the Sentry organizations the saved token can read.
#[tauri::command]
#[specta::specta]
pub async fn agents_mail_sentry_check() -> AppResult<String> {
    sentry_api::check().await
}

/// Mail that went to an automation thread in the last 7 days.
#[tauri::command]
#[specta::specta]
pub async fn agents_mail_sent(state: State<'_, AppState>) -> AppResult<Vec<SentMark>> {
    state.db.call(|c| store::sent_marks(c)).await
}
