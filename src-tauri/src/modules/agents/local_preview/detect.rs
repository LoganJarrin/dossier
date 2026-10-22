//! Pure choices for a local preview: the package manager (from the lockfile),
//! the script (`dev`, else `start`, nothing else ever), and the exact argv
//! for the install and the dev server.

use serde_json::Value;

pub const FIRST_PORT: u16 = 3100;
pub const LAST_PORT: u16 = 3199;
/// package.json larger than this is not read.
pub const MAX_PACKAGE_JSON: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pm {
    Pnpm,
    Yarn,
    Npm,
    Bun,
}

impl Pm {
    pub fn program(self) -> &'static str {
        match self {
            Pm::Pnpm => "pnpm",
            Pm::Yarn => "yarn",
            Pm::Npm => "npm",
            Pm::Bun => "bun",
        }
    }
}

/// The package manager the lockfile names, `files` being the worktree root's
/// file names. Several lockfiles: pnpm, then bun, yarn, npm. None: npm.
pub fn package_manager(files: &[&str]) -> (Pm, bool) {
    let has = |n: &str| files.contains(&n);
    if has("pnpm-lock.yaml") {
        (Pm::Pnpm, true)
    } else if has("bun.lockb") || has("bun.lock") {
        (Pm::Bun, true)
    } else if has("yarn.lock") {
        (Pm::Yarn, true)
    } else if has("package-lock.json") || has("npm-shrinkwrap.json") {
        (Pm::Npm, true)
    } else {
        (Pm::Npm, false)
    }
}

/// `dev` when package.json defines it, else `start`; None otherwise.
pub fn pick_script(package_json: &Value) -> Option<&'static str> {
    let scripts = &package_json["scripts"];
    ["dev", "start"]
        .into_iter()
        .find(|s| scripts[*s].as_str().is_some_and(|cmd| !cmd.trim().is_empty()))
}

fn strings(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| s.to_string()).collect()
}

/// The install, frozen to the lockfile when there is one.
pub fn install_args(pm: Pm, has_lock: bool) -> Vec<String> {
    match (pm, has_lock) {
        (Pm::Pnpm, _) => strings(&["install", "--frozen-lockfile"]),
        (Pm::Yarn, _) => strings(&["install", "--frozen-lockfile"]),
        (Pm::Bun, _) => strings(&["install", "--frozen-lockfile"]),
        (Pm::Npm, true) => strings(&["ci", "--no-audit", "--no-fund"]),
        (Pm::Npm, false) => strings(&["install", "--no-audit", "--no-fund"]),
    }
}

/// `<pm> run <script> --port <port>` (npm needs `--` before script args).
pub fn run_args(pm: Pm, script: &str, port: u16) -> Vec<String> {
    let port = port.to_string();
    match pm {
        Pm::Npm => strings(&["run", script, "--", "--port", &port]),
        _ => strings(&["run", script, "--port", &port]),
    }
}

/// How the UI names the command.
pub fn describe(pm: Pm, args: &[String]) -> String {
    format!("{} {}", pm.program(), args.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn package_manager_from_lockfile() {
        assert_eq!(package_manager(&["package.json", "pnpm-lock.yaml"]), (Pm::Pnpm, true));
        assert_eq!(package_manager(&["yarn.lock"]), (Pm::Yarn, true));
        assert_eq!(package_manager(&["bun.lockb"]), (Pm::Bun, true));
        assert_eq!(package_manager(&["bun.lock", "yarn.lock"]), (Pm::Bun, true));
        assert_eq!(package_manager(&["package-lock.json"]), (Pm::Npm, true));
        assert_eq!(package_manager(&["package.json"]), (Pm::Npm, false));
    }

    #[test]
    fn script_is_dev_then_start_only() {
        assert_eq!(pick_script(&json!({"scripts": {"dev": "next dev", "start": "next start"}})), Some("dev"));
        assert_eq!(pick_script(&json!({"scripts": {"start": "vite"}})), Some("start"));
        assert_eq!(pick_script(&json!({"scripts": {"dev": "  ", "build": "x"}})), None);
        assert_eq!(pick_script(&json!({"scripts": {"serve": "x"}})), None);
        assert_eq!(pick_script(&json!({})), None);
    }

    #[test]
    fn argv_is_fixed() {
        assert_eq!(install_args(Pm::Pnpm, true), ["install", "--frozen-lockfile"]);
        assert_eq!(install_args(Pm::Npm, true), ["ci", "--no-audit", "--no-fund"]);
        assert_eq!(install_args(Pm::Npm, false)[0], "install");
        assert_eq!(run_args(Pm::Pnpm, "dev", 3100), ["run", "dev", "--port", "3100"]);
        assert_eq!(run_args(Pm::Npm, "start", 3101), ["run", "start", "--", "--port", "3101"]);
        assert_eq!(describe(Pm::Bun, &run_args(Pm::Bun, "dev", 3102)), "bun run dev --port 3102");
    }
}
