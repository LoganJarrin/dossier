//! Process plumbing for the local preview: spawning a fixed program in its
//! own process group (so stopping it takes the whole dev server tree with
//! it), streaming output lines, killing the group, and port checks.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::{Child, Command};

use super::detect::{FIRST_PORT, LAST_PORT};
use crate::core::error::{AppError, AppResult};

/// Longest output line kept.
const MAX_LINE: usize = 500;

/// Spawn `program args…` in `dir` as a new process group leader. No shell:
/// the program and argv come from `detect`, never from text.
pub fn spawn(program: &str, args: &[String], dir: &Path, port: Option<u16>) -> AppResult<Child> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(dir)
        .env("PATH", crate::core::proc::augmented_path())
        .env("BROWSER", "none")
        .env("NO_COLOR", "1")
        .env("FORCE_COLOR", "0")
        .env("CI", "1")
        .env_remove("CLAUDECODE")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(p) = port {
        cmd.env("PORT", p.to_string());
    }
    #[cfg(unix)]
    cmd.process_group(0);
    cmd.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            AppError::External(format!("{program} is not installed or not on PATH."))
        } else {
            AppError::External(format!("Could not start {program}: {e}"))
        }
    })
}

/// Forward each output line (trimmed, capped) to `sink` until the stream ends.
pub fn pipe<R, F>(stream: Option<R>, sink: F)
where
    R: AsyncRead + Unpin + Send + 'static,
    F: Fn(String) + Send + 'static,
{
    let Some(s) = stream else { return };
    tokio::spawn(async move {
        let mut lines = BufReader::new(s).lines();
        while let Ok(Some(l)) = lines.next_line().await {
            let line: String = strip_ansi(&l).chars().take(MAX_LINE).collect();
            sink(line);
        }
    });
}

/// Remove ANSI escape sequences (colours, cursor moves) some tools print anyway.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for n in chars.by_ref() {
                    if n.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        if c != '\r' {
            out.push(c);
        }
    }
    out
}

/// SIGTERM the whole group, then SIGKILL after `grace`.
pub fn kill_group(pgid: i32, grace: Duration) {
    if pgid <= 1 {
        return;
    }
    #[cfg(unix)]
    {
        // SAFETY: killpg only sends a signal to a process group Dossier created.
        unsafe {
            libc::killpg(pgid, libc::SIGTERM);
        }
        std::thread::spawn(move || {
            std::thread::sleep(grace);
            // SAFETY: as above; ESRCH (already gone) is harmless.
            unsafe {
                libc::killpg(pgid, libc::SIGKILL);
            }
        });
    }
}

/// Something accepts connections on localhost:`port` (IPv4 or IPv6).
pub async fn port_answers(port: u16) -> bool {
    for host in ["127.0.0.1", "::1"] {
        let try_ = tokio::time::timeout(Duration::from_millis(500), tokio::net::TcpStream::connect((host, port))).await;
        if matches!(try_, Ok(Ok(_))) {
            return true;
        }
    }
    false
}

/// The first port from 3100 nothing listens on.
pub async fn free_port() -> Option<u16> {
    for p in FIRST_PORT..=LAST_PORT {
        let bindable = std::net::TcpListener::bind(("127.0.0.1", p)).is_ok();
        if bindable && !port_answers(p).await {
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::strip_ansi;

    #[test]
    fn ansi_is_removed() {
        assert_eq!(strip_ansi("\u{1b}[32m✓\u{1b}[39m Ready in 1.2s\r"), "✓ Ready in 1.2s");
        assert_eq!(strip_ansi("plain"), "plain");
    }
}
