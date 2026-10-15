//! Running one allowlisted tool (`tools`). A GUI app starts with a minimal
//! PATH, so the program is looked up in fixed folders first and then with
//! `command -v` in a login shell (bounded by a timeout). It runs without a
//! shell, stdin closed, with a 10-minute limit; the tail of stderr becomes
//! the error message.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use super::tools::{self, Tool};

pub const RUN_TIMEOUT: Duration = Duration::from_secs(600);
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(5);
/// Characters of stderr kept for the owner.
const TAIL: usize = 300;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolError {
    /// The program (or what it needs, like Xcode) is not on this Mac.
    NotInstalled(String),
    Failed(String),
}

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ToolError::NotInstalled(m) | ToolError::Failed(m) => f.write_str(m),
        }
    }
}

/// `v22.11.0` → (22, 11, 0); anything else sorts first.
fn node_version(name: &str) -> (u32, u32, u32) {
    let mut it = name.trim_start_matches('v').split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    (it.next().unwrap_or(0), it.next().unwrap_or(0), it.next().unwrap_or(0))
}

/// The newest nvm-installed node among these folder names (pure).
pub fn newest_node<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    names.into_iter().filter(|n| n.starts_with('v')).max_by_key(|n| node_version(n))
}

/// Folders searched for a program, in order.
pub fn fixed_dirs(home: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = vec!["/opt/homebrew/bin".into(), "/usr/local/bin".into()];
    for rel in [".local/bin", "Library/pnpm", ".local/share/pnpm", ".volta/bin", ".bun/bin", ".npm-global/bin", ".cargo/bin"] {
        v.push(home.join(rel));
    }
    let nvm = home.join(".nvm/versions/node");
    if let Ok(entries) = std::fs::read_dir(&nvm) {
        let names: Vec<String> = entries.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        if let Some(n) = newest_node(names.iter().map(String::as_str)) {
            v.push(nvm.join(n).join("bin"));
        }
    }
    v.extend(["/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(PathBuf::from));
    v
}

async fn login_shell_lookup(bin: &str) -> Option<PathBuf> {
    let script = format!("command -v {bin}");
    let mut cmd = tokio::process::Command::new("/bin/zsh");
    cmd.arg("-lc")
        .arg(&script)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let out = tokio::time::timeout(LOOKUP_TIMEOUT, cmd.output()).await.ok()?.ok()?;
    let line = String::from_utf8_lossy(&out.stdout).lines().next()?.trim().to_string();
    let p = PathBuf::from(line);
    (p.is_absolute() && p.is_file()).then_some(p)
}

/// Locate an allowlisted program. Unknown names are never looked up.
pub async fn resolve(bin: &str, home: &Path) -> Option<PathBuf> {
    if !tools::is_known_bin(bin) {
        return None;
    }
    if let Some(p) = fixed_dirs(home).into_iter().map(|d| d.join(bin)).find(|p| p.is_file()) {
        return Some(p);
    }
    login_shell_lookup(bin).await
}

/// PATH for the child: its own folder first (npm needs the node beside it).
fn child_path(program: &Path, home: &Path) -> String {
    let own = program.parent().map(Path::to_path_buf).into_iter();
    std::env::join_paths(own.chain(fixed_dirs(home))).map(|p| p.to_string_lossy().to_string()).unwrap_or_default()
}

async fn output(program: &Path, args: &[&str], home: &Path, limit: Duration) -> Result<(), ToolError> {
    let name = program.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(args)
        .current_dir(home)
        .env("PATH", child_path(program, home))
        .env("HOMEBREW_NO_AUTO_UPDATE", "1")
        .env("HOMEBREW_NO_ENV_HINTS", "1")
        .env("NONINTERACTIVE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let out = match tokio::time::timeout(limit, cmd.output()).await {
        Err(_) => return Err(ToolError::Failed(format!("{name} took longer than {} minutes and was stopped.", limit.as_secs() / 60))),
        Ok(Err(e)) => return Err(ToolError::Failed(format!("Could not start {name}: {e}"))),
        Ok(Ok(o)) => o,
    };
    if out.status.success() {
        return Ok(());
    }
    let err = crate::core::text::tail(&String::from_utf8_lossy(&out.stderr), TAIL);
    let code = out.status.code().map(|c| c.to_string()).unwrap_or_else(|| "a signal".into());
    Err(ToolError::Failed(if err.is_empty() { format!("{name} stopped with exit code {code}.") } else { format!("{name}: {err}") }))
}

/// Run one allowlisted tool to completion.
pub async fn run(tool: Tool, home: &Path) -> Result<(), ToolError> {
    if let Some((bin, args)) = tool.requires {
        let check = resolve(bin, home).await.ok_or_else(|| ToolError::NotInstalled(format!("{bin} is not installed.")))?;
        if output(&check, args, home, LOOKUP_TIMEOUT).await.is_err() {
            return Err(ToolError::NotInstalled(format!("{} needs Xcode or its command line tools.", tool.bin)));
        }
    }
    let program =
        resolve(tool.bin, home).await.ok_or_else(|| ToolError::NotInstalled(format!("{} is not installed.", tool.bin)))?;
    log::info!("storage: running {}", tool.line());
    output(&program, tool.args, home, RUN_TIMEOUT).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_newest_node() {
        assert_eq!(newest_node(["v9.11.2", "v22.3.0", "v18.20.1", ".DS_Store"]), Some("v22.3.0"));
        assert_eq!(newest_node(["v22.3.0", "v22.11.0"]), Some("v22.11.0"));
        assert_eq!(newest_node(Vec::<&str>::new()), None);
    }

    #[test]
    fn fixed_dirs_start_with_homebrew_and_end_with_the_system() {
        let d = fixed_dirs(Path::new("/nonexistent-home"));
        assert_eq!(d[0], PathBuf::from("/opt/homebrew/bin"));
        assert!(d.contains(&PathBuf::from("/nonexistent-home/.local/bin")));
        assert_eq!(d.last(), Some(&PathBuf::from("/sbin")));
    }

    #[test]
    fn unknown_programs_are_never_looked_up() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        assert_eq!(rt.block_on(resolve("rm", Path::new("/"))), None);
        assert_eq!(rt.block_on(resolve("ls; rm -rf ~", Path::new("/"))), None);
    }
}
