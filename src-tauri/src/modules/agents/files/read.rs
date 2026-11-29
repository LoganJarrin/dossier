//! Reading one worktree file for the read-only viewer: text up to 1 MB
//! (the rest cut with a notice), images as base64, anything else binary.

use std::io::Read;
use std::path::Path;

use base64::Engine as _;
use serde::Serialize;

use super::paths;
use crate::core::error::{AppError, AppResult};

pub const MAX_TEXT: usize = 1024 * 1024;
pub const MAX_IMAGE: u64 = 10 * 1024 * 1024;
/// Git's rule: a NUL byte in the first 8000 bytes means binary.
const SNIFF: usize = 8000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileBody {
    Text { text: String, truncated: bool },
    /// Base64 of the file; shown through an `<img>` only.
    Image { mime: String, data: String },
    Binary,
    /// An image over the size limit.
    TooLarge,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FileView {
    pub path: String,
    pub size: u64,
    pub body: FileBody,
}

pub fn image_mime(rel: &str) -> Option<&'static str> {
    let ext = Path::new(rel).extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

/// The bytes as text, or None when they look binary. `truncated` means the
/// read stopped early, so a character cut at the end is not a sign of binary.
pub fn decode(mut bytes: Vec<u8>, truncated: bool) -> Option<String> {
    if bytes[..bytes.len().min(SNIFF)].contains(&0) {
        return None;
    }
    match std::str::from_utf8(&bytes) {
        Ok(_) => {}
        Err(e) if truncated && e.error_len().is_none() => bytes.truncate(e.valid_up_to()),
        Err(_) => return None,
    }
    String::from_utf8(bytes).ok()
}

fn open_no_follow(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt as _;
    std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(path)
}

/// Read `rel` inside `root` for the viewer.
pub fn read(root: &Path, rel: &str) -> AppResult<FileView> {
    let full = paths::resolve(root, rel)?;
    // The resolved path has no symlinks left; O_NOFOLLOW refuses one swapped in since.
    let file = open_no_follow(&full)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(AppError::invalid("that is not a regular file"));
    }
    let size = meta.len();
    let body = if let Some(mime) = image_mime(rel) {
        if size > MAX_IMAGE {
            FileBody::TooLarge
        } else {
            let mut bytes = Vec::with_capacity(size as usize);
            file.take(MAX_IMAGE).read_to_end(&mut bytes)?;
            FileBody::Image { mime: mime.to_string(), data: base64::engine::general_purpose::STANDARD.encode(&bytes) }
        }
    } else {
        let mut bytes = Vec::with_capacity((size as usize).min(MAX_TEXT + 1));
        file.take(MAX_TEXT as u64 + 1).read_to_end(&mut bytes)?;
        let truncated = bytes.len() > MAX_TEXT;
        bytes.truncate(MAX_TEXT);
        match decode(bytes, truncated) {
            Some(text) => FileBody::Text { text, truncated },
            None => FileBody::Binary,
        }
    };
    Ok(FileView { path: rel.to_string(), size, body })
}
