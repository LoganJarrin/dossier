//! Tauri commands for mail folders, rules, school domains, local dismissals
//! and the reader. Nothing here writes to Gmail (the scope is gmail.readonly),
//! and message bodies fetched for the reader are never stored.

use serde::Serialize;
use tauri::{AppHandle, State};

use super::classify::BUILTIN;
use super::inbox::{self, MailInbox};
use super::store::{self, CustomFolder, RuleDto};
use crate::core::error::{AppError, AppResult};
use crate::core::AppState;
use crate::modules::integrations::google::gmail_message::{self, FullMessage};
use super::messages;
use crate::modules::integrations::accounts::store as repo;
use crate::modules::integrations::sync::emit_updated;

const MAX_IDS: usize = 500;

fn check_account(account: &str) -> AppResult<()> {
    if !crate::core::validate::is_email(account) {
        return Err(AppError::invalid("That is not a valid account email."));
    }
    Ok(())
}

fn check_ids(ids: &[String]) -> AppResult<()> {
    let ok = !ids.is_empty()
        && ids.len() <= MAX_IDS
        && ids.iter().all(|id| !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric()));
    if ok {
        Ok(())
    } else {
        Err(AppError::invalid("Message ids are missing or malformed."))
    }
}

fn check_folder_id(id: &str) -> AppResult<()> {
    let ok = !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'));
    if ok {
        Ok(())
    } else {
        Err(AppError::invalid("That folder id is malformed."))
    }
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FolderOption {
    pub id: String,
    pub name: String,
    pub builtin: bool,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MailConfig {
    pub folders: Vec<FolderOption>,
    pub rules: Vec<RuleDto>,
    /// Entered by the owner.
    pub school_domains: Vec<String>,
    /// Inferred from the school calendar and education accounts.
    pub detected_school_domains: Vec<String>,
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_mail_inbox(state: State<'_, AppState>) -> AppResult<MailInbox> {
    state.db.call(|c| inbox::load(c)).await
}

/// One message in full for the in-app reader, fetched from Gmail on demand.
/// The account must be connected with mail on. Opening it does not mark it
/// read in Gmail (read-only scope), and the body is not stored.
#[tauri::command]
#[specta::specta]
pub async fn integrations_mail_message(state: State<'_, AppState>, account: String, id: String) -> AppResult<FullMessage> {
    check_account(&account)?;
    check_ids(std::slice::from_ref(&id))?;
    let email = account.clone();
    let connected = state.db.call(move |c| repo::get_account(c, &email)).await?;
    if !connected.is_some_and(|a| a.mail_enabled) {
        return Err(AppError::not_found("mail account"));
    }
    let token = crate::modules::integrations::accounts::token(&state.db, &account).await?;
    gmail_message::fetch_full(&token, &account, &id).await
}

/// The message id to open for a thread, for digest lines stored before they
/// carried one: the thread's newest synced message, else the thread id
/// (Gmail's id for the thread's first message). Reads only the local table.
#[tauri::command]
#[specta::specta]
pub async fn integrations_mail_resolve(state: State<'_, AppState>, account: String, thread_id: String) -> AppResult<String> {
    check_account(&account)?;
    check_ids(std::slice::from_ref(&thread_id))?;
    state.db.call(move |c| messages::message_for_thread(c, &account, &thread_id)).await
}

/// Hide messages in Dossier only; Gmail keeps them unread.
#[tauri::command]
#[specta::specta]
pub async fn integrations_mail_dismiss(
    app: AppHandle,
    state: State<'_, AppState>,
    account: String,
    message_ids: Vec<String>,
) -> AppResult<()> {
    check_account(&account)?;
    check_ids(&message_ids)?;
    state.db.call(move |c| store::dismiss(c, &account, &message_ids)).await?;
    emit_updated(&app, "mail");
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_mail_restore(
    app: AppHandle,
    state: State<'_, AppState>,
    account: String,
    message_ids: Vec<String>,
) -> AppResult<()> {
    check_account(&account)?;
    check_ids(&message_ids)?;
    state.db.call(move |c| store::restore(c, &account, &message_ids)).await?;
    emit_updated(&app, "mail");
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_mail_config(state: State<'_, AppState>) -> AppResult<MailConfig> {
    state
        .db
        .call(|c| {
            let mut folders: Vec<FolderOption> =
                BUILTIN.iter().map(|f| FolderOption { id: f.id.into(), name: f.name.into(), builtin: true }).collect();
            folders.extend(
                store::list_custom_folders(c)?
                    .into_iter()
                    .map(|f| FolderOption { id: f.id, name: f.name, builtin: false }),
            );
            let rules = store::list_rules(c)?
                .into_iter()
                .map(|r| RuleDto { id: r.id, pattern: r.pattern, folder: r.folder })
                .collect();
            Ok(MailConfig {
                folders,
                rules,
                school_domains: store::configured_school_domains(c),
                detected_school_domains: store::detected_school_domains(c, crate::modules::integrations::school::context(c).calendar.as_ref())?,
            })
        })
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_mail_folder_create(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
) -> AppResult<CustomFolder> {
    let folder = state.db.call(move |c| store::create_folder(c, &name)).await?;
    emit_updated(&app, "mail");
    Ok(folder)
}

/// Delete a custom folder and its rules, then re-file its mail.
#[tauri::command]
#[specta::specta]
pub async fn integrations_mail_folder_delete(app: AppHandle, state: State<'_, AppState>, id: String) -> AppResult<()> {
    check_folder_id(&id)?;
    if !id.starts_with("c_") {
        return Err(AppError::invalid("Built-in folders cannot be deleted."));
    }
    let n = state
        .db
        .call(move |c| {
            let n = store::delete_folder(c, &id)?;
            store::refile_all(c)?;
            Ok(n)
        })
        .await?;
    if n == 0 {
        return Err(AppError::not_found("folder"));
    }
    emit_updated(&app, "mail");
    Ok(())
}

/// Add or replace "sender or domain → folder", then re-file stored mail.
#[tauri::command]
#[specta::specta]
pub async fn integrations_mail_rule_set(
    app: AppHandle,
    state: State<'_, AppState>,
    pattern: String,
    folder: String,
) -> AppResult<RuleDto> {
    let pattern = store::normalise_pattern(&pattern)?;
    check_folder_id(&folder)?;
    let rule = state
        .db
        .call(move |c| {
            let rule = store::upsert_rule(c, &pattern, &folder)?;
            store::refile_all(c)?;
            Ok(rule)
        })
        .await?;
    emit_updated(&app, "mail");
    Ok(rule)
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_mail_rule_delete(app: AppHandle, state: State<'_, AppState>, id: i64) -> AppResult<()> {
    let n = state
        .db
        .call(move |c| {
            let n = store::delete_rule(c, id)?;
            store::refile_all(c)?;
            Ok(n)
        })
        .await?;
    if n == 0 {
        return Err(AppError::not_found("rule"));
    }
    emit_updated(&app, "mail");
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn integrations_mail_school_domains_set(
    app: AppHandle,
    state: State<'_, AppState>,
    domains: Vec<String>,
) -> AppResult<Vec<String>> {
    if domains.len() > 10 || domains.iter().any(|d| d.len() > 253) {
        return Err(AppError::invalid("Add at most 10 school domains."));
    }
    let saved = state
        .db
        .call(move |c| {
            let saved = store::set_school_domains(c, &domains)?;
            store::refile_all(c)?;
            Ok(saved)
        })
        .await?;
    emit_updated(&app, "mail");
    Ok(saved)
}
