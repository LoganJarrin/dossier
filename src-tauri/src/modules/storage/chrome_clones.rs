//! Chrome update leftovers. On each update Google Chrome copies itself into
//! `<DARWIN_USER_DIR>/../X/com.google.Chrome.code_sign_clone/code_sign_clone.<random>`
//! (about 1 GB each) and never removes the old copies. Only the newest can be
//! in use by a running Chrome, so every older copy is safe to delete.
//!
//! The folder is found through `confstr(_CS_DARWIN_USER_DIR)`, never a fixed
//! path. Nothing outside that one folder is ever touched: every path deleted
//! is a direct child named `code_sign_clone.*`, and no symbolic link is
//! followed. Deleting is permanent because the Trash sits on the same volume
//! and would free nothing.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use super::model::Finding;

pub const KIND: &str = "chrome_clone";
pub const FOLDER: &str = "com.google.Chrome.code_sign_clone";
pub const PREFIX: &str = "code_sign_clone.";
/// The sibling of DARWIN_USER_DIR's `0` folder that holds the copies.
const SIBLING: &str = "X";
/// The last component of DARWIN_USER_DIR.
const USER_DIR_NAME: &str = "0";
/// The automatic cleanup runs at most this often.
pub const EVERY_DAYS: i64 = 30;

/// One `code_sign_clone.*` folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leftover {
    pub path: PathBuf,
    /// Modification time of the folder itself, Unix seconds.
    pub mtime: i64,
    /// Allocated bytes inside.
    pub bytes: u64,
    pub files: u64,
}

/// What a delete pass did.
#[derive(Debug, Default)]
pub struct Deleted {
    pub removed: Vec<Leftover>,
    /// Sentences for the owner, one per copy that could not be deleted.
    pub errors: Vec<String>,
}

impl Deleted {
    pub fn bytes(&self) -> u64 {
        self.removed.iter().map(|l| l.bytes).sum()
    }
}

/// The copies to delete (pure): everything but the newest. Copies that share
/// the newest modification time are all kept, since any of them may be the
/// one Chrome runs from.
pub fn pick_deletable(copies: &[Leftover]) -> Vec<Leftover> {
    let Some(newest) = copies.iter().map(|c| c.mtime).max() else { return Vec::new() };
    let mut out: Vec<Leftover> = copies.iter().filter(|c| c.mtime < newest).cloned().collect();
    out.sort_by(|a, b| a.mtime.cmp(&b.mtime).then_with(|| a.path.cmp(&b.path)));
    out
}

fn name_is_clone(name: &str) -> bool {
    name.strip_prefix(PREFIX).is_some_and(|rest| {
        !rest.is_empty() && !rest.starts_with('.') && rest.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    })
}

/// `base` is the Chrome copies folder itself (pure): named
/// `com.google.Chrome.code_sign_clone`, inside a folder named `X`.
pub fn is_base(base: &Path) -> bool {
    base.is_absolute()
        && base.file_name().is_some_and(|n| n == FOLDER)
        && base.parent().and_then(|p| p.file_name()).is_some_and(|n| n == SIBLING)
}

/// Whether `path` may be deleted (pure): a direct child of `base` named
/// `code_sign_clone.*`, with no `.` or `..` component.
pub fn validate(path: &Path, base: &Path) -> Result<(), String> {
    if !is_base(base) {
        return Err("That is not Chrome's update-copies folder.".into());
    }
    // Checked on the text: `Path::components` drops `.` and repeated slashes.
    let plain = path.to_str().is_some_and(|s| !s.contains("//") && !s.ends_with('/') && !s.split('/').any(|c| c == "." || c == ".."));
    if !path.is_absolute() || !plain {
        return Err(format!("{} is not a plain absolute path.", path.display()));
    }
    if path.parent() != Some(base) {
        return Err(format!("{} is not directly inside Chrome's update-copies folder.", path.display()));
    }
    match path.file_name().and_then(|n| n.to_str()) {
        Some(name) if name_is_clone(name) => Ok(()),
        _ => Err(format!("{} is not one of Chrome's update copies.", path.display())),
    }
}

/// Whether the automatic cleanup is due (pure): never run, 30 days since the
/// last run, or a last run in the future (the clock was moved back).
pub fn due(last: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    match last {
        None => true,
        Some(t) => now - t >= chrono::Duration::days(EVERY_DAYS) || t - now > chrono::Duration::days(1),
    }
}

/// The copies folder for a DARWIN_USER_DIR value (pure): its `0` swapped
/// for `X`, then the Chrome folder.
pub fn folder_for(user_dir: &Path) -> Option<PathBuf> {
    if !user_dir.is_absolute() || user_dir.file_name().is_none_or(|n| n != USER_DIR_NAME) {
        return None;
    }
    Some(user_dir.parent()?.join(SIBLING).join(FOLDER))
}

#[cfg(target_os = "macos")]
fn darwin_user_dir() -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let mut buf = vec![0u8; 1024];
    // SAFETY: `buf` is writable for its full length; confstr writes at most
    // that many bytes, including the terminating NUL.
    let n = unsafe { libc::confstr(libc::_CS_DARWIN_USER_DIR, buf.as_mut_ptr() as *mut libc::c_char, buf.len()) };
    if n == 0 || n > buf.len() {
        return None;
    }
    let s = std::ffi::CStr::from_bytes_until_nul(&buf).ok()?;
    Some(PathBuf::from(std::ffi::OsStr::from_bytes(s.to_bytes())))
}

#[cfg(not(target_os = "macos"))]
fn darwin_user_dir() -> Option<PathBuf> {
    None
}

fn is_real_dir(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_dir())
}

/// The copies folder on this Mac, resolved (`/var` → `/private/var`), when it
/// exists and neither it nor its `X` parent is a symbolic link.
pub fn base() -> Option<PathBuf> {
    let folder = folder_for(&darwin_user_dir()?)?;
    if !is_real_dir(folder.parent()?) || !is_real_dir(&folder) {
        return None;
    }
    let canon = std::fs::canonicalize(&folder).ok()?;
    is_base(&canon).then_some(canon)
}

/// Allocated bytes and file count under `dir`, never following a link.
fn dir_size(dir: &Path) -> (u64, u64) {
    let (mut bytes, mut files) = (0u64, 0u64);
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(m) = std::fs::symlink_metadata(e.path()) else { continue };
            bytes = bytes.saturating_add(super::fsmeta::stat(&m).bytes);
            if m.file_type().is_dir() {
                stack.push(e.path());
            } else {
                files += 1;
            }
        }
    }
    (bytes, files)
}

/// Every `code_sign_clone.*` folder directly inside `base` (links skipped).
pub fn list(base: &Path) -> std::io::Result<Vec<Leftover>> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(base)?.flatten() {
        let path = e.path();
        if validate(&path, base).is_err() {
            continue;
        }
        let Ok(m) = std::fs::symlink_metadata(&path) else { continue };
        if !m.file_type().is_dir() {
            continue;
        }
        let own = super::fsmeta::stat(&m);
        let (bytes, files) = dir_size(&path);
        out.push(Leftover { path, mtime: own.mtime, bytes: bytes.saturating_add(own.bytes), files });
    }
    Ok(out)
}

/// The copies to delete right now, listed fresh from disk.
pub fn deletable(base: &Path) -> std::io::Result<Vec<Leftover>> {
    Ok(pick_deletable(&list(base)?))
}

/// Delete every copy but the newest, checking each path again just before.
/// Blocking; run it off the async runtime.
pub fn delete_old(base: &Path) -> Deleted {
    let mut done = Deleted::default();
    if !is_base(base) {
        done.errors.push("Chrome's update-copies folder could not be confirmed.".into());
        return done;
    }
    let picked = match deletable(base) {
        Ok(p) => p,
        Err(e) => {
            done.errors.push(format!("Could not read Chrome's update copies: {e}"));
            return done;
        }
    };
    for l in picked {
        match delete_one(&l.path, base) {
            Ok(()) => done.removed.push(l),
            Err(e) => done.errors.push(e),
        }
    }
    log::info!("storage: deleted {} old Chrome update copies ({} bytes)", done.removed.len(), done.bytes());
    done
}

fn delete_one(path: &Path, base: &Path) -> Result<(), String> {
    validate(path, base)?;
    let m = std::fs::symlink_metadata(path).map_err(|_| format!("{} no longer exists.", path.display()))?;
    if m.file_type().is_symlink() || !m.file_type().is_dir() {
        return Err(format!("{} is not a plain folder, so Dossier leaves it alone.", path.display()));
    }
    // remove_dir_all never follows symbolic links inside the folder.
    std::fs::remove_dir_all(path).map_err(|e| format!("Could not delete {}: {e}", path.display()))
}

/// Findings for the scan: the copies a cleanup would delete today.
pub fn findings() -> Vec<Finding> {
    let Some(base) = base() else { return Vec::new() };
    deletable(&base)
        .unwrap_or_default()
        .into_iter()
        .map(|l| Finding {
            kind: KIND.to_string(),
            path: l.path.to_string_lossy().into_owned(),
            bytes: l.bytes,
            files: l.files,
            newest: Some(l.mtime),
            project_newest: None,
            worktree: None,
        })
        .collect()
}

/// Whether `path` is one of this Mac's Chrome copies (for Reveal in Finder).
pub fn is_copy_path(path: &str) -> bool {
    base().is_some_and(|b| validate(Path::new(path), &b).is_ok())
}

/// The script line for one copy, through `getconf` rather than a fixed path.
pub fn script_line(path: &str) -> String {
    let name = Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or("");
    if !name_is_clone(name) {
        return format!("# {} is not one of Chrome's update copies; skipped.", super::script::sq(path));
    }
    format!("rm -rf -- \"$(getconf DARWIN_USER_DIR)\"/../{SIBLING}/{FOLDER}/{}", super::script::sq(name))
}

#[cfg(test)]
#[path = "chrome_clones_tests.rs"]
mod tests;
