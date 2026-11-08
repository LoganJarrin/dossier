//! Running other programs. GUI apps on macOS start with a minimal PATH, so
//! every subprocess gets the usual install folders added, never prompts, and
//! stops at a timeout.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use super::error::{AppError, AppResult};
use super::text::tail;

/// Install folders searched after PATH, in order.
pub fn extra_path_dirs() -> Vec<PathBuf> {
    let home = dirs::home_dir().unwrap_or_default();
    let mut v: Vec<PathBuf> = vec![home.join(".claude/local")];
    for rel in [".local/bin", ".npm-global/bin", ".bun/bin", ".cargo/bin"] {
        v.push(home.join(rel));
    }
    v.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    v
}

fn search_dirs() -> Vec<PathBuf> {
    let path: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    path.into_iter().chain(extra_path_dirs()).collect()
}

/// PATH plus [`extra_path_dirs`], for child processes.
pub fn augmented_path() -> String {
    std::env::join_paths(search_dirs()).map(|p| p.to_string_lossy().to_string()).unwrap_or_default()
}

/// The first `name` on PATH or in [`extra_path_dirs`].
pub fn find(name: &str) -> Option<PathBuf> {
    search_dirs().into_iter().map(|d| d.join(name)).find(|c| c.is_file())
}

/// What a finished program printed.
#[derive(Debug, Clone)]
pub struct Output {
    pub code: Option<i32>,
    /// Trailing whitespace trimmed.
    pub stdout: String,
    /// Trailing whitespace trimmed.
    pub stderr: String,
}

impl Output {
    pub fn ok(&self) -> bool {
        self.code == Some(0)
    }
}

fn not_installed(program: &str) -> String {
    if program == "gh" {
        "The GitHub CLI (gh) is not installed or not on PATH. Install it with `brew install gh`, run `gh auth login`, then try again.".into()
    } else {
        format!("{program} is not installed or not on PATH.")
    }
}

fn label<S: AsRef<str>>(args: &[S]) -> String {
    args.iter().take(3).map(AsRef::as_ref).collect::<Vec<_>>().join(" ")
}

/// Run `program args…` in `dir`. Only a missing program, a spawn failure or
/// the timeout is an error; a non-zero exit comes back in [`Output::code`].
pub async fn exec<S: AsRef<str>>(program: &str, dir: &Path, args: &[S], timeout: Duration) -> AppResult<Output> {
    exec_with(program, dir, args, &[], None, timeout).await
}

/// [`exec`] with extra environment variables and, when `stdin` is given,
/// those bytes written to the program's standard input.
pub async fn exec_with<S: AsRef<str>>(
    program: &str,
    dir: &Path,
    args: &[S],
    envs: &[(&str, &str)],
    stdin: Option<&[u8]>,
    timeout: Duration,
) -> AppResult<Output> {
    let mut cmd = Command::new(program);
    cmd.args(args.iter().map(AsRef::as_ref))
        .current_dir(dir)
        .env("PATH", augmented_path())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("NO_COLOR", "1")
        .envs(envs.iter().copied())
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let input = stdin.map(<[u8]>::to_vec);
    let fut = async move {
        let mut child = cmd.spawn()?;
        if let (Some(bytes), Some(mut pipe)) = (input, child.stdin.take()) {
            use tokio::io::AsyncWriteExt as _;
            pipe.write_all(&bytes).await?;
            drop(pipe);
        }
        Ok::<_, std::io::Error>(child.wait_with_output().await?)
    };
    let out = match tokio::time::timeout(timeout, fut).await {
        Err(_) => {
            return Err(AppError::External(format!(
                "`{program} {}` took longer than {}s and was stopped.",
                label(args),
                timeout.as_secs()
            )))
        }
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => return Err(AppError::External(not_installed(program))),
        Ok(Err(e)) => return Err(AppError::External(format!("Could not run {program}: {e}"))),
        Ok(Ok(o)) => o,
    };
    Ok(Output {
        code: out.status.code(),
        stdout: String::from_utf8_lossy(&out.stdout).trim_end().to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).trim_end().to_string(),
    })
}

/// [`exec`], with a non-zero exit as an error carrying the end of stderr.
pub async fn run<S: AsRef<str>>(program: &str, dir: &Path, args: &[S], timeout: Duration) -> AppResult<String> {
    let out = exec(program, dir, args, timeout).await?;
    if out.ok() {
        Ok(out.stdout)
    } else {
        let first = args.first().map(AsRef::as_ref).unwrap_or("");
        Err(AppError::External(format!("{program} {first} failed: {}", tail(&out.stderr, 400))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn runs_and_reports_failures() {
        let dir = std::env::temp_dir();
        assert_eq!(run("echo", &dir, &["hi"], Duration::from_secs(5)).await.unwrap(), "hi");
        let out = exec("sh", &dir, &["-c", "echo oops >&2; exit 3"], Duration::from_secs(5)).await.unwrap();
        assert!(!out.ok());
        assert_eq!(out.stderr, "oops");
        let err = run("sh", &dir, &["-c", "echo oops >&2; exit 3"], Duration::from_secs(5)).await.unwrap_err();
        assert!(err.to_string().contains("oops"));
        let piped = exec_with("sh", &dir, &["-c", "printf \"$X:\"; cat"], &[("X", "env")], Some(b"in".as_slice()), Duration::from_secs(5)).await.unwrap();
        assert_eq!(piped.stdout, "env:in");
        let missing = exec("definitely-not-a-program", &dir, &[""; 0], Duration::from_secs(5)).await.unwrap_err();
        assert!(missing.to_string().contains("not installed"));
    }

    #[test]
    fn path_adds_install_folders() {
        assert!(augmented_path().contains("/opt/homebrew/bin"));
    }
}
