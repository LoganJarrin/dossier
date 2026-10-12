//! Google Drive v3, used only for backups: one app-created folder named
//! "Dossier Backups", uploads into it, and listing / deleting what Dossier put
//! there. Needs the `drive.file` scope, which only reaches files this app
//! created; an account connected before that scope existed must reconnect.

use std::sync::LazyLock;
use std::time::Duration;

use reqwest::header::{CONTENT_LENGTH, CONTENT_TYPE, LOCATION};
use reqwest::Client;
use serde::Deserialize;
use serde_json::json;

use crate::core::error::{AppError, AppResult};
use crate::core::http;

pub const DRIVE_FILE_SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
pub const FOLDER_NAME: &str = "Dossier Backups";
pub const RECONNECT_FOR_DRIVE: &str = "Reconnect this Google account to allow Drive backups.";
const FOLDER_MIME: &str = "application/vnd.google-apps.folder";
const FILES_URL: &str = "https://www.googleapis.com/drive/v3/files";
const UPLOAD_URL: &str = "https://www.googleapis.com/upload/drive/v3/files";
const TOKENINFO_URL: &str = "https://oauth2.googleapis.com/tokeninfo";
/// Google's limit for a multipart upload; bigger files go up resumably.
const MULTIPART_MAX: usize = 5 * 1024 * 1024;
const SERVICE: &str = "Google Drive";

/// Uploads can be large: 5 min total, 10 s to connect.
static UPLOAD: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .timeout(Duration::from_secs(300))
        .connect_timeout(Duration::from_secs(10))
        .build()
        .unwrap_or_else(|_| Client::new())
});

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct DriveFile {
    pub id: String,
    pub name: String,
}

#[derive(Deserialize)]
struct FileList {
    #[serde(default)]
    files: Vec<DriveFile>,
}

#[derive(Deserialize)]
struct TokenInfo {
    #[serde(default)]
    scope: String,
}

/// Whether a space-separated OAuth scope string includes `drive.file`.
pub fn has_drive_scope(scopes: &str) -> bool {
    scopes.split_whitespace().any(|s| s == DRIVE_FILE_SCOPE)
}

/// Drive ids are URL-safe base64-ish; anything else never reaches a query.
pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 200 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn folder_query() -> String {
    format!("name = '{FOLDER_NAME}' and mimeType = '{FOLDER_MIME}' and trashed = false and 'root' in parents")
}

pub fn children_query(folder_id: &str) -> AppResult<String> {
    if !is_valid_id(folder_id) {
        return Err(AppError::External("Google Drive returned an unexpected folder id".into()));
    }
    Ok(format!("'{folder_id}' in parents and trashed = false"))
}

/// A `multipart/related` body: JSON metadata, then the file bytes.
pub fn multipart_body(boundary: &str, metadata: &str, mime: &str, data: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(data.len() + metadata.len() + 256);
    body.extend_from_slice(format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n").as_bytes());
    body.extend_from_slice(metadata.as_bytes());
    body.extend_from_slice(format!("\r\n--{boundary}\r\nContent-Type: {mime}\r\n\r\n").as_bytes());
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

/// Whether this access token carries `drive.file`. A 403 for missing scopes
/// later still maps to the same reconnect message.
pub async fn token_allows_drive(token: &str) -> AppResult<bool> {
    let req = http::API.get(TOKENINFO_URL).query(&[("access_token", token)]);
    let info: TokenInfo = http::get_json("Google sign-in", req).await?;
    Ok(has_drive_scope(&info.scope))
}

fn scope_error(e: AppError) -> AppError {
    match &e {
        AppError::External(m) if m.contains("HTTP 403") && m.to_lowercase().contains("scope") => {
            AppError::External(RECONNECT_FOR_DRIVE.into())
        }
        _ => e,
    }
}

async fn list(token: &str, q: &str) -> AppResult<Vec<DriveFile>> {
    let req = http::API.get(FILES_URL).bearer_auth(token).query(&[
        ("q", q),
        ("fields", "files(id,name)"),
        ("spaces", "drive"),
        ("pageSize", "200"),
        ("orderBy", "createdTime desc"),
    ]);
    let list: FileList = http::get_json(SERVICE, req).await.map_err(scope_error)?;
    Ok(list.files)
}

/// The id of the "Dossier Backups" folder, creating it the first time.
pub async fn ensure_folder(token: &str) -> AppResult<String> {
    if let Some(f) = list(token, &folder_query()).await?.into_iter().next() {
        return Ok(f.id);
    }
    let req = http::API
        .post(FILES_URL)
        .bearer_auth(token)
        .query(&[("fields", "id,name")])
        .json(&json!({ "name": FOLDER_NAME, "mimeType": FOLDER_MIME }));
    let f: DriveFile = http::get_json(SERVICE, req).await.map_err(scope_error)?;
    Ok(f.id)
}

/// Files Dossier put in the folder, newest first.
pub async fn list_children(token: &str, folder_id: &str) -> AppResult<Vec<DriveFile>> {
    list(token, &children_query(folder_id)?).await
}

/// Upload `data` as `name` into `folder_id`; returns the new file's id.
pub async fn upload(token: &str, folder_id: &str, name: &str, mime: &str, data: Vec<u8>) -> AppResult<String> {
    let metadata = json!({ "name": name, "parents": [folder_id] }).to_string();
    if data.len() <= MULTIPART_MAX {
        let boundary = format!("dossier-{}", uuid::Uuid::new_v4().simple());
        let req = UPLOAD
            .post(UPLOAD_URL)
            .bearer_auth(token)
            .query(&[("uploadType", "multipart"), ("fields", "id,name")])
            .header(CONTENT_TYPE, format!("multipart/related; boundary={boundary}"))
            .body(multipart_body(&boundary, &metadata, mime, &data));
        let f: DriveFile = http::get_json(SERVICE, req).await.map_err(scope_error)?;
        return Ok(f.id);
    }
    // Resumable: open a session, then send every byte in one PUT.
    let start = UPLOAD
        .post(UPLOAD_URL)
        .bearer_auth(token)
        .query(&[("uploadType", "resumable"), ("fields", "id,name")])
        .header(CONTENT_TYPE, "application/json; charset=UTF-8")
        .header("X-Upload-Content-Type", mime)
        .header("X-Upload-Content-Length", data.len().to_string())
        .body(metadata);
    let res = http::send(SERVICE, start).await.map_err(scope_error)?;
    let session = res
        .headers()
        .get(LOCATION)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .ok_or_else(|| AppError::External("Google Drive did not open an upload session".into()))?;
    let put = UPLOAD
        .put(session)
        .header(CONTENT_TYPE, mime)
        .header(CONTENT_LENGTH, data.len().to_string())
        .body(data);
    let f: DriveFile = http::get_json(SERVICE, put).await.map_err(scope_error)?;
    Ok(f.id)
}

pub async fn delete(token: &str, file_id: &str) -> AppResult<()> {
    if !is_valid_id(file_id) {
        return Err(AppError::External("Google Drive returned an unexpected file id".into()));
    }
    let req = http::API.delete(format!("{FILES_URL}/{file_id}")).bearer_auth(token);
    http::send(SERVICE, req).await.map_err(scope_error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_the_drive_scope() {
        assert!(has_drive_scope("openid https://www.googleapis.com/auth/drive.file email"));
        assert!(!has_drive_scope("openid https://www.googleapis.com/auth/drive.readonly"));
        assert!(!has_drive_scope(""));
    }

    #[test]
    fn ids_are_checked_before_queries() {
        assert!(is_valid_id("1AbC_d-9"));
        assert!(!is_valid_id("x' or name contains '"));
        assert!(!is_valid_id(""));
        assert!(children_query("abc").unwrap().starts_with("'abc' in parents"));
        assert!(children_query("a'b").is_err());
        assert!(folder_query().contains("name = 'Dossier Backups'"));
    }

    #[test]
    fn multipart_body_has_both_parts() {
        let body = multipart_body("B", r#"{"name":"x"}"#, "application/zip", b"DATA");
        let s = String::from_utf8(body).unwrap();
        assert!(s.starts_with("--B\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{\"name\":\"x\"}\r\n"));
        assert!(s.contains("\r\n--B\r\nContent-Type: application/zip\r\n\r\nDATA\r\n--B--\r\n"));
    }

    #[test]
    fn scope_failures_become_a_reconnect_hint() {
        let e = scope_error(AppError::External(
            "Google Drive answered HTTP 403: Request had insufficient authentication scopes.".into(),
        ));
        assert_eq!(e.to_string(), RECONNECT_FOR_DRIVE);
        let other = scope_error(AppError::External("Google Drive answered HTTP 500: boom".into()));
        assert!(other.to_string().contains("500"));
    }
}
