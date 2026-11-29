//! Files the control API puts on disk: `cli.json` (port and token, mode
//! 0600) in Dossier's app data folder for local tools, and the `dossier`
//! shell CLI the owner can install to `~/.local/bin`.

use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::core::error::{AppError, AppResult};

pub const CONFIG_FILE: &str = "cli.json";
/// The script with `@APP_ID@` where Dossier's data folder name goes.
const CLI_TEMPLATE: &str = include_str!("dossier.sh");
const APP_ID_SLOT: &str = "@APP_ID@";
/// The second line of every version of the script, so an older copy can be
/// replaced while anything else at that path is left alone.
pub const CLI_MARKER: &str = "# dossier-cli: managed by Dossier";

/// The `dossier` script as installed: the template with this build's bundle
/// identifier, so it finds `cli.json` in this build's data folder.
pub fn cli_script() -> &'static str {
    static SCRIPT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SCRIPT.get_or_init(|| CLI_TEMPLATE.replace(APP_ID_SLOT, crate::core::app_id::get()))
}

/// One key per line, the token in hex, so the shell CLI can read it with sed.
pub fn config_text(port: u16, token: &str) -> String {
    format!("{{\n  \"version\": 1,\n  \"port\": {port},\n  \"token\": \"{token}\",\n  \"url\": \"http://127.0.0.1:{port}\"\n}}\n")
}

/// Write `contents` to `path` through a temp file created with `mode`, then
/// rename it over the old one; the mode is set again in case umask narrowed it.
fn write_atomic(path: &Path, contents: &str, mode: u32) -> AppResult<()> {
    let dir = path.parent().ok_or_else(|| AppError::Internal(format!("{} has no folder", path.display())))?;
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.tmp", uuid::Uuid::new_v4().simple()));
    let res = (|| -> AppResult<()> {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(mode).open(&tmp)?;
        f.write_all(contents.as_bytes())?;
        f.sync_all()?;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode))?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

pub fn write_config(path: &Path, port: u16, token: &str) -> AppResult<()> {
    write_atomic(path, &config_text(port, token), 0o600)
}

pub fn remove_config(path: &Path) -> AppResult<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// `~/.local/bin/dossier`.
pub fn cli_path(home: &Path) -> PathBuf {
    home.join(".local/bin/dossier")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum CliState {
    Missing,
    /// This build's script.
    Installed,
    /// An older version of the script.
    Outdated,
    /// Some other file (or a link or folder) is at that path.
    Foreign,
}

pub fn cli_state(path: &Path) -> CliState {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return CliState::Missing };
    if !meta.file_type().is_file() {
        return CliState::Foreign;
    }
    match std::fs::read_to_string(path) {
        Ok(s) if s == cli_script() => CliState::Installed,
        Ok(s) if s.lines().take(3).any(|l| l == CLI_MARKER) => CliState::Outdated,
        _ => CliState::Foreign,
    }
}

/// Install (or update) the script at `path`, mode 0755. Refuses when
/// something else is there; never needs elevated rights.
pub fn install_cli(path: &Path) -> AppResult<CliState> {
    match cli_state(path) {
        CliState::Installed => Ok(CliState::Installed),
        CliState::Foreign => Err(AppError::Conflict(format!(
            "{} already exists and is not Dossier's script; move it away first",
            path.display()
        ))),
        CliState::Missing | CliState::Outdated => {
            write_atomic(path, cli_script(), 0o755)?;
            Ok(CliState::Installed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("dossier-control-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn config_is_private_and_readable_by_sed() {
        let d = tmp_dir();
        let p = d.join("app/cli.json");
        write_config(&p, 4567, "ab12").unwrap();
        let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(v["port"], 4567);
        assert_eq!(v["token"], "ab12");
        assert!(config_text(1, "t").lines().any(|l| l == "  \"port\": 1,"));
        write_config(&p, 4568, "cd34").unwrap();
        assert!(std::fs::read_to_string(&p).unwrap().contains("cd34"));
        remove_config(&p).unwrap();
        remove_config(&p).unwrap();
        assert!(!p.exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn install_refuses_a_different_file() {
        let d = tmp_dir();
        let p = cli_path(&d);
        assert_eq!(cli_state(&p), CliState::Missing);
        assert_eq!(install_cli(&p).unwrap(), CliState::Installed);
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(cli_state(&p), CliState::Installed);
        std::fs::write(&p, format!("#!/bin/sh\n{CLI_MARKER}\necho old\n")).unwrap();
        assert_eq!(cli_state(&p), CliState::Outdated);
        assert_eq!(install_cli(&p).unwrap(), CliState::Installed);
        std::fs::write(&p, "#!/bin/sh\necho mine\n").unwrap();
        assert_eq!(cli_state(&p), CliState::Foreign);
        assert!(matches!(install_cli(&p), Err(AppError::Conflict(_))));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "#!/bin/sh\necho mine\n");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn the_script_carries_its_marker() {
        let script = cli_script();
        assert!(script.starts_with("#!/bin/sh\n"));
        assert_eq!(script.lines().nth(1), Some(CLI_MARKER));
        assert!(!script.contains("eval"));
    }

    #[test]
    fn the_script_reads_cli_json_from_this_build_s_data_folder() {
        assert_eq!(CLI_TEMPLATE.matches(APP_ID_SLOT).count(), 1);
        let support = &crate::core::app_id::home_dirs().support;
        assert!(cli_script().contains(&format!("\"$HOME/{support}/{CONFIG_FILE}\"")));
        assert!(!cli_script().contains(APP_ID_SLOT));
    }
}
