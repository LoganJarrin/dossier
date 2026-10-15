//! Platform file facts the scanner needs: allocated size, device, inode,
//! link count and modification time. Unix reads them from `lstat`; other
//! platforms fall back to the apparent size and no hard-link detection.

use std::fs::Metadata;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stat {
    /// Allocated bytes on disk (blocks × 512 on Unix).
    pub bytes: u64,
    pub dev: u64,
    pub ino: u64,
    pub nlink: u64,
    /// Modification time, Unix seconds.
    pub mtime: i64,
}

#[cfg(unix)]
pub fn stat(m: &Metadata) -> Stat {
    use std::os::unix::fs::MetadataExt;
    Stat { bytes: m.blocks().saturating_mul(512), dev: m.dev(), ino: m.ino(), nlink: m.nlink(), mtime: m.mtime() }
}

#[cfg(not(unix))]
pub fn stat(m: &Metadata) -> Stat {
    let mtime = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    Stat { bytes: m.len(), dev: 0, ino: 0, nlink: 1, mtime }
}

/// Lower the calling thread to background priority: lowest CPU priority and
/// throttled disk I/O on macOS. The scanner runs on its own thread, so this
/// never affects the rest of the app.
#[cfg(target_os = "macos")]
pub fn lower_thread_priority() {
    // SAFETY: setpriority only reads its integer arguments; who = 0 is the calling thread.
    let rc = unsafe { libc::setpriority(libc::PRIO_DARWIN_THREAD, 0, libc::PRIO_DARWIN_BG) };
    if rc != 0 {
        log::warn!("storage: could not lower the scan thread's priority");
    }
}

#[cfg(not(target_os = "macos"))]
pub fn lower_thread_priority() {}

/// Total, free (available to the owner) and used bytes of the volume
/// holding `path`.
#[cfg(unix)]
pub fn disk(path: &std::path::Path) -> Option<super::model::Disk> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c` is a valid NUL-terminated path and `s` a writable statvfs.
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    let unit = s.f_frsize as u64;
    let total = (s.f_blocks as u64).saturating_mul(unit);
    let free = (s.f_bavail as u64).saturating_mul(unit);
    Some(super::model::Disk { total, free, used: total.saturating_sub(free) })
}

#[cfg(not(unix))]
pub fn disk(_path: &std::path::Path) -> Option<super::model::Disk> {
    None
}
