//! One running shell: a reader thread filling a bounded buffer (a shell
//! printing faster than the webview draws blocks instead of growing
//! memory), a waiter thread that owns the child, and a task that sends the
//! buffer to the webview in ~16 ms batches.

use std::io::{Read, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use portable_pty::MasterPty;

use super::batch::{take_batch, BATCH_CAP};
use super::pty::{self, Spawned};
use crate::core::error::{AppError, AppResult};

/// Output held for the webview before the reader stops reading.
const MAX_PENDING: usize = 1024 * 1024;
const BATCH_EVERY: Duration = Duration::from_millis(16);
/// How long a hung-up shell gets before SIGKILL.
const KILL_GRACE: Duration = Duration::from_secs(2);
/// Passes (~16 ms each) the flusher waits after the shell exits for the
/// reader's end of file, which a background job holding the PTY can delay.
const EXIT_DRAIN_PASSES: u8 = 6;

#[derive(Default)]
struct Buf {
    bytes: Vec<u8>,
    /// The reader hit end of file (every holder of the PTY's other end is gone).
    eof: bool,
    /// The shell exited; its exit code when it had one.
    exited: Option<Option<u32>>,
    /// The tab closed or the thread was archived: stop sending.
    closed: bool,
    /// Passes spent waiting for end of file after the exit.
    drain_passes: u8,
}

pub struct Shared {
    buf: Mutex<Buf>,
    space: Condvar,
    wake: tokio::sync::Notify,
}

impl Shared {
    fn new() -> Shared {
        Shared { buf: Mutex::new(Buf::default()), space: Condvar::new(), wake: tokio::sync::Notify::new() }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Buf> {
        self.buf.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn has_exited(&self) -> bool {
        self.lock().exited.is_some()
    }
}

/// What the flusher found on one pass.
pub enum Next {
    Batch(String),
    /// Nothing to send until more output arrives.
    Wait,
    /// The shell exited; look again shortly for its last output.
    Retry,
    /// The shell exited and its output has been sent.
    Exited(Option<u32>),
    Closed,
}

impl Shared {
    pub fn next(&self) -> Next {
        let mut b = self.lock();
        if b.closed {
            return Next::Closed;
        }
        let last = b.eof || b.exited.is_some();
        let batch = take_batch(&mut b.bytes, BATCH_CAP, last);
        if let Some(text) = batch {
            drop(b);
            self.space.notify_all();
            return Next::Batch(text);
        }
        match b.exited {
            Some(_) if !b.eof && b.drain_passes < EXIT_DRAIN_PASSES => {
                b.drain_passes += 1;
                Next::Retry
            }
            Some(code) => Next::Exited(code),
            None => Next::Wait,
        }
    }

    pub async fn wait_for_output(&self) {
        self.wake.notified().await;
    }
}

/// The parts the commands use: input, resize and the pid to signal.
pub struct Session {
    writer: Mutex<Box<dyn Write + Send>>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    pid: Option<u32>,
    pub shared: Arc<Shared>,
}

impl Session {
    /// Start the reader and waiter threads for a spawned shell.
    pub fn start(sp: Spawned) -> AppResult<Arc<Session>> {
        let shared = Arc::new(Shared::new());
        let Spawned { master, reader, writer, mut child, pid } = sp;
        let s1 = shared.clone();
        std::thread::Builder::new()
            .name("term-reader".into())
            .spawn(move || read_loop(reader, &s1))
            .map_err(|e| AppError::Internal(format!("terminal reader: {e}")))?;
        let s2 = shared.clone();
        std::thread::Builder::new()
            .name("term-waiter".into())
            .spawn(move || {
                let code = child.wait().ok().map(|st| st.exit_code());
                s2.lock().exited = Some(code);
                s2.space.notify_all();
                s2.wake.notify_one();
            })
            .map_err(|e| AppError::Internal(format!("terminal waiter: {e}")))?;
        Ok(Arc::new(Session { writer: Mutex::new(writer), master: Mutex::new(master), pid, shared }))
    }

    pub fn write(&self, bytes: &[u8]) -> AppResult<()> {
        let mut w = self.writer.lock().map_err(|_| AppError::Internal("terminal input is unavailable".into()))?;
        w.write_all(bytes)?;
        w.flush()?;
        Ok(())
    }

    pub fn resize(&self, cols: u16, rows: u16) -> AppResult<()> {
        let m = self.master.lock().map_err(|_| AppError::Internal("terminal is unavailable".into()))?;
        m.resize(pty::size(cols, rows)).map_err(|e| AppError::External(format!("could not resize the terminal: {e}")))
    }

    /// Stop sending output and hang up the shell; SIGKILL follows if it is
    /// still running after a grace period.
    pub fn kill(&self) {
        {
            let mut b = self.shared.lock();
            b.closed = true;
            b.bytes.clear();
        }
        self.shared.space.notify_all();
        self.shared.wake.notify_one();
        let Some(pid) = self.pid else { return };
        if self.shared.has_exited() {
            return;
        }
        pty::signal(pid, libc::SIGHUP);
        let shared = self.shared.clone();
        let _ = std::thread::Builder::new().name("term-kill".into()).spawn(move || {
            std::thread::sleep(KILL_GRACE);
            // The waiter reaps the shell, so until `exited` is set the pid
            // still names it.
            if !shared.has_exited() {
                pty::signal(pid, libc::SIGKILL);
            }
        });
    }

    /// App exit: hang up now, SIGKILL whatever is left shortly after.
    pub fn hang_up(&self) {
        if let (Some(pid), false) = (self.pid, self.shared.has_exited()) {
            pty::signal(pid, libc::SIGHUP);
        }
    }

    pub fn kill_now_if_running(&self) {
        if let (Some(pid), false) = (self.pid, self.shared.has_exited()) {
            pty::signal(pid, libc::SIGKILL);
        }
    }
}

fn read_loop(mut reader: Box<dyn Read + Send>, shared: &Shared) {
    let mut chunk = vec![0u8; 16 * 1024];
    loop {
        let n = match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            // macOS reports EIO once the shell side is closed.
            Err(_) => break,
        };
        let mut b = shared.lock();
        while b.bytes.len() >= MAX_PENDING && !b.closed {
            b = shared.space.wait(b).unwrap_or_else(|p| p.into_inner());
        }
        if b.closed {
            // Keep draining so the shell is never blocked on a full PTY
            // while it is being hung up.
            continue;
        }
        b.bytes.extend_from_slice(&chunk[..n]);
        drop(b);
        shared.wake.notify_one();
    }
    shared.lock().eof = true;
    shared.wake.notify_one();
}

/// Send batches until the shell exits or the tab closes. `emit` returns
/// false when the webview is gone.
pub async fn flush_loop(shared: Arc<Shared>, mut emit: impl FnMut(String) -> bool) -> Next {
    loop {
        match shared.next() {
            Next::Batch(text) => {
                if !emit(text) {
                    return Next::Closed;
                }
                tokio::time::sleep(BATCH_EVERY).await;
            }
            Next::Wait => {
                shared.wait_for_output().await;
                // Let a burst of output collect into one batch.
                tokio::time::sleep(BATCH_EVERY).await;
            }
            Next::Retry => tokio::time::sleep(BATCH_EVERY).await,
            done => return done,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(f: impl FnOnce(&mut Buf)) -> Shared {
        let s = Shared::new();
        f(&mut s.lock());
        s
    }

    #[test]
    fn closing_wins_over_pending_output() {
        let s = with(|b| {
            b.bytes = b"hello".to_vec();
            b.closed = true;
        });
        assert!(matches!(s.next(), Next::Closed));
    }

    #[test]
    fn a_held_character_waits_while_running_and_flushes_on_exit() {
        let s = with(|b| b.bytes = vec![b'a', 0xC3]);
        assert!(matches!(s.next(), Next::Batch(t) if t == "a"));
        assert!(matches!(s.next(), Next::Wait), "half a character waits for the rest");
        s.lock().exited = Some(Some(0));
        assert!(matches!(s.next(), Next::Batch(t) if t == "\u{FFFD}"), "the shell is gone, so it goes as is");
    }

    #[test]
    fn exit_is_reported_once_output_has_drained() {
        let s = with(|b| {
            b.bytes = b"bye".to_vec();
            b.exited = Some(Some(3));
            b.eof = true;
        });
        assert!(matches!(s.next(), Next::Batch(t) if t == "bye"));
        assert!(matches!(s.next(), Next::Exited(Some(3))));
    }

    #[test]
    fn exit_without_end_of_file_waits_a_few_passes() {
        let s = with(|b| b.exited = Some(None));
        for _ in 0..EXIT_DRAIN_PASSES {
            assert!(matches!(s.next(), Next::Retry), "the reader may still hold the last bytes");
        }
        assert!(matches!(s.next(), Next::Exited(None)), "a background job holding the PTY does not hide the exit forever");
    }
}
