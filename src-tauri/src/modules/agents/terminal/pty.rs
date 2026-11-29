//! Starting the owner's login shell on a PTY. This is the owner's own shell,
//! not an agent's: it runs with their permissions, outside the agent
//! sandbox and path guard.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};

use crate::core::error::{AppError, AppResult};

pub const MIN_COLS: u16 = 2;
pub const MAX_COLS: u16 = 500;
pub const MIN_ROWS: u16 = 1;
pub const MAX_ROWS: u16 = 200;

/// Multiplexer and dev-server variables that describe the process that
/// launched Dossier, not this shell (adapted from t3code
/// apps/server/src/terminal/Manager.ts, TERMINAL_ENV_BLOCKLIST).
const ENV_BLOCKLIST: &[&str] = &["PORT", "TMUX", "TMUX_PANE", "STY", "WINDOW", "ZELLIJ", "ZELLIJ_SESSION_NAME", "ZELLIJ_PANE_ID", "TERM_PROGRAM_VERSION"];

pub fn size(cols: u16, rows: u16) -> PtySize {
    PtySize { cols: cols.clamp(MIN_COLS, MAX_COLS), rows: rows.clamp(MIN_ROWS, MAX_ROWS), pixel_width: 0, pixel_height: 0 }
}

/// `$SHELL` when it names an executable by absolute path, else the login
/// shell from the user database, else zsh (macOS's default).
pub fn pick_shell(env_shell: Option<&str>, db_shell: Option<&str>, exists: impl Fn(&Path) -> bool) -> PathBuf {
    [env_shell, db_shell]
        .into_iter()
        .flatten()
        .map(str::trim)
        .map(Path::new)
        .find(|p| p.is_absolute() && exists(p))
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("/bin/zsh"))
}

fn user_db_shell() -> Option<String> {
    // SAFETY: getpwuid returns a pointer into static storage (or null); the
    // shell string is copied out before anything else can call it again on
    // this thread.
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if pw.is_null() || (*pw).pw_shell.is_null() {
            return None;
        }
        std::ffi::CStr::from_ptr((*pw).pw_shell).to_str().ok().map(str::to_string)
    }
}

pub fn shell() -> PathBuf {
    let env = std::env::var("SHELL").ok();
    pick_shell(env.as_deref(), user_db_shell().as_deref(), |p| p.is_file())
}

pub struct Spawned {
    pub master: Box<dyn MasterPty + Send>,
    pub reader: Box<dyn Read + Send>,
    pub writer: Box<dyn Write + Send>,
    pub child: Box<dyn Child + Send + Sync>,
    pub pid: Option<u32>,
}

fn pty_err(what: &str, e: impl std::fmt::Display) -> AppError {
    AppError::External(format!("could not {what}: {e}"))
}

/// `shell -l` in `cwd` on a new PTY of the given size.
pub fn spawn(shell: &Path, cwd: &Path, cols: u16, rows: u16) -> AppResult<Spawned> {
    let pair = native_pty_system().openpty(size(cols, rows)).map_err(|e| pty_err("open a terminal", e))?;
    let mut cmd = CommandBuilder::new(shell);
    cmd.arg("-l");
    cmd.cwd(cwd);
    for k in ENV_BLOCKLIST {
        cmd.env_remove(k);
    }
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("TERM_PROGRAM", "Dossier");
    // Apps opened from Finder often start without a locale, and the shell
    // then mangles every non-ASCII character.
    if std::env::var_os("LANG").is_none() && std::env::var_os("LC_ALL").is_none() {
        cmd.env("LANG", "en_US.UTF-8");
    }
    let child = pair.slave.spawn_command(cmd).map_err(|e| pty_err("start your shell", e))?;
    // The slave end belongs to the shell now; keeping it open here would
    // hide the shell's exit from the reader.
    drop(pair.slave);
    let reader = pair.master.try_clone_reader().map_err(|e| pty_err("read the terminal", e))?;
    let writer = pair.master.take_writer().map_err(|e| pty_err("write to the terminal", e))?;
    let pid = child.process_id();
    Ok(Spawned { master: pair.master, reader, writer, child, pid })
}

/// Hang up the shell's process group (the shell passes it on to its jobs),
/// or just the shell when the group is already gone.
pub fn signal(pid: u32, sig: libc::c_int) {
    let Ok(pid) = i32::try_from(pid) else { return };
    if pid <= 1 {
        return;
    }
    // SAFETY: plain kill(2) calls on a pid this process spawned.
    unsafe {
        if libc::kill(-pid, sig) != 0 {
            libc::kill(pid, sig);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_choice() {
        let all = |_: &Path| true;
        let none = |_: &Path| false;
        assert_eq!(pick_shell(Some("/opt/homebrew/bin/fish"), Some("/bin/zsh"), all), PathBuf::from("/opt/homebrew/bin/fish"));
        assert_eq!(pick_shell(Some("fish"), Some("/bin/bash"), all), PathBuf::from("/bin/bash"), "a bare name is not trusted");
        assert_eq!(pick_shell(Some(""), None, all), PathBuf::from("/bin/zsh"));
        assert_eq!(pick_shell(Some("/gone/zsh"), Some("/gone/bash"), none), PathBuf::from("/bin/zsh"));
        assert_eq!(pick_shell(None, Some(" /bin/bash "), all), PathBuf::from("/bin/bash"));
    }

    #[test]
    fn sizes_are_clamped() {
        let s = size(0, 0);
        assert_eq!((s.cols, s.rows), (MIN_COLS, MIN_ROWS));
        let s = size(9999, 9999);
        assert_eq!((s.cols, s.rows), (MAX_COLS, MAX_ROWS));
        let s = size(120, 30);
        assert_eq!((s.cols, s.rows), (120, 30));
    }
}
