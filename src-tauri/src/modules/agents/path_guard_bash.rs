//! Conservative Bash check for the path guard. Every word that looks like a
//! path, every redirection target and every `cd` is resolved against the
//! roots; commands that inherently reach outside (open, osascript, ssh,
//! mdfind…) are refused outright. When the text cannot be checked (eval, an
//! unknown variable, a path built from `$(…)`) the call is refused with a
//! reason so the agent can rephrase. This is a heuristic over command text:
//! a program the agent runs can still compute paths at run time.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::path_guard::{self as pg, Access, Denial, Place, Roots, Verdict};
use super::path_guard_shell::{lex, Tok, Word};

const MAX_DEPTH: u8 = 4;
/// Here-docs can carry whole files, so the limit is generous.
const MAX_LEN: usize = 200_000;
const SEPARATORS: &[&str] = &["&&", "||", ";", ";;", "|", "|&", "&", "(", ")"];
const DENIED: &[&str] = &[
    "open", "xdg-open", "osascript", "sudo", "su", "doas", "chroot", "mdfind", "locate", "mlocate", "plocate", "defaults",
    "security", "launchctl", "ssh", "scp", "sftp", "screencapture", "dscl", "crontab", "diskutil", "hdiutil", "mount", "umount",
];
const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh", "fish"];
const KEYWORDS: &[&str] = &["if", "then", "else", "elif", "do", "while", "until", "{", "!", "time", "[[", "function"];
const CLOSERS: &[&str] = &["fi", "done", "esac", "}", "]]"];
const BIN_DIRS: &[&str] = &["/usr/bin", "/bin", "/usr/sbin", "/sbin", "/opt/homebrew/bin", "/usr/local/bin"];
const READ_ONLY: &[&str] = &[
    "cat", "head", "tail", "less", "more", "ls", "tree", "wc", "grep", "egrep", "fgrep", "rg", "ag", "ack", "file", "stat",
    "du", "diff", "cmp", "comm", "cut", "jq", "md5", "md5sum", "shasum", "sha1sum", "sha256sum", "xxd", "hexdump", "od",
    "strings", "nl", "column", "realpath", "readlink", "basename", "dirname", "test", "[", "echo", "printf", "pwd", "which",
    "type", "true", "false", ":", "bat", "fd", "tr",
];
const GIT_READ: &[&str] = &[
    "status", "log", "show", "diff", "blame", "ls-files", "ls-tree", "rev-parse", "cat-file", "grep", "shortlog", "describe",
    "show-ref", "merge-base", "rev-list", "name-rev", "annotate", "for-each-ref", "count-objects", "check-ignore", "help", "version",
];
const MESSAGE_FLAGS: &[&str] = &["-m", "--message", "--title", "--body", "--notes", "--subject"];
const INTERPRETERS: &[&str] = &["python", "python3", "node", "ruby", "perl", "php", "deno", "bun"];
const CODE_FLAGS: &[&str] = &["-c", "-e", "-p", "--eval", "--print"];
/// Destination is the last positional argument; earlier ones are only read.
const COPIERS: &[&str] = &["cp", "rsync", "install", "ln", "ditto"];

fn no(target: &str, reason: &str) -> Denial {
    Denial { target: target.chars().take(160).collect(), reason: reason.to_string() }
}

/// Check a whole Bash command run from `cwd`.
pub fn check(cmd: &str, roots: &Roots, cwd: &Path) -> Verdict {
    match check_depth(cmd, roots, cwd, 0) {
        Ok(()) => Verdict::Allow,
        Err(d) => Verdict::Deny(d),
    }
}

fn check_depth(cmd: &str, roots: &Roots, cwd: &Path, depth: u8) -> Result<(), Denial> {
    if depth > MAX_DEPTH || cmd.len() > MAX_LEN {
        return Err(no("the command", "too long or nested too deeply for Dossier to check"));
    }
    let lexed = lex(cmd).map_err(|e| no("the command", &format!("shell text Dossier cannot check ({e})")))?;
    let mut sh = Shell { roots, cwd: pg::canonical(&pg::normalize(cwd)), defined: defined_vars(&lexed.toks), depth };
    for inner in &lexed.substs {
        check_depth(inner, roots, &sh.cwd, depth + 1)?;
    }
    sh.undefined_vars(&lexed.toks)?;
    for simple in split(&lexed.toks) {
        sh.simple(&simple)?;
    }
    Ok(())
}

/// One simple command: its words and its redirections (operator, target).
struct Simple<'t> {
    words: Vec<&'t Word>,
    redirects: Vec<(&'t str, Option<&'t Word>)>,
}

fn split(toks: &[Tok]) -> Vec<Simple<'_>> {
    let mut out = Vec::new();
    let mut cur = Simple { words: Vec::new(), redirects: Vec::new() };
    let mut awaiting = false;
    for t in toks {
        match t {
            Tok::Op(op) if SEPARATORS.contains(&op.as_str()) => {
                out.push(std::mem::replace(&mut cur, Simple { words: Vec::new(), redirects: Vec::new() }));
                awaiting = false;
            }
            Tok::Op(op) => {
                cur.redirects.push((op.as_str(), None));
                awaiting = true;
            }
            Tok::Word(w) if awaiting => {
                if let Some(last) = cur.redirects.last_mut() {
                    last.1 = Some(w);
                }
                awaiting = false;
            }
            Tok::Word(w) => cur.words.push(w),
        }
    }
    out.push(cur);
    out
}

fn assignment_name(text: &str) -> Option<&str> {
    let (name, _) = text.split_once('=')?;
    let mut chars = name.chars();
    let first = chars.next()?;
    ((first.is_ascii_alphabetic() || first == '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')).then_some(name)
}

/// Variables the command defines itself (assignments, `for x in`, `read x`).
fn defined_vars(toks: &[Tok]) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut prev: Option<&str> = None;
    let mut reading = false;
    for t in toks {
        let Tok::Word(w) = t else {
            reading = false;
            prev = None;
            continue;
        };
        let text = w.text.as_str();
        if let Some(name) = assignment_name(text) {
            if !w.subst {
                out.insert(name.to_string());
            }
        } else if matches!(prev, Some("for") | Some("select")) || (reading && !text.starts_with('-')) {
            out.insert(text.to_string());
        }
        if text == "read" {
            reading = true;
        }
        prev = Some(text);
    }
    out
}

fn is_message_flag(text: &str) -> bool {
    MESSAGE_FLAGS.contains(&text)
}

fn git_read_only(args: &[&Word]) -> bool {
    let words: Vec<&str> = args.iter().map(|w| w.text.as_str()).collect();
    let Some((sub, rest)) = words.split_first() else { return true };
    let flags_only = |ok: &[&str]| rest.iter().all(|r| ok.contains(r));
    GIT_READ.contains(sub)
        || (*sub == "branch" && flags_only(&["-a", "-r", "-v", "-vv", "--list", "--show-current", "--all"]))
        || (*sub == "remote" && flags_only(&["-v", "show", "get-url", "origin"]))
        || (*sub == "stash" && matches!(rest.first(), Some(&"list") | Some(&"show")))
        || (*sub == "worktree" && rest.first() == Some(&"list"))
        || (*sub == "config" && rest.iter().any(|r| matches!(*r, "--get" | "--list" | "-l" | "--get-all")))
}

fn read_only(name: &str, args: &[&Word]) -> bool {
    let has = |flags: &[&str]| args.iter().any(|w| flags.iter().any(|f| w.text == *f || w.text.starts_with(&format!("{f}="))));
    match name {
        "sed" => !args.iter().any(|w| w.text.starts_with("-i") || w.text.starts_with("--in-place")),
        "find" => !has(&["-delete", "-exec", "-execdir", "-ok", "-okdir", "-fprint", "-fprint0", "-fprintf", "-fls"]),
        "git" => git_read_only(args),
        _ => READ_ONLY.contains(&name),
    }
}

/// `${NAME}` → `$NAME`, so the braces are not mistaken for a glob.
fn unbrace_vars(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(i) = rest.find("${") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        match after.find('}') {
            Some(j) if j > 0 && after[..j].chars().all(|c| c.is_ascii_alphanumeric() || c == '_') => {
                out.push('$');
                out.push_str(&after[..j]);
                rest = &after[j + 1..];
            }
            _ => {
                out.push_str("${");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

struct Shell<'r> {
    roots: &'r Roots,
    cwd: PathBuf,
    defined: HashSet<String>,
    depth: u8,
}

#[path = "path_guard_bash_cmd.rs"]
mod cmd;

impl Shell<'_> {
    fn undefined_vars(&self, toks: &[Tok]) -> Result<(), Denial> {
        for t in toks {
            let Tok::Word(w) = t else { continue };
            for v in &w.vars {
                if !matches!(v.as_str(), "HOME" | "PWD" | "CLAUDE_PROJECT_DIR") && !self.defined.contains(v) {
                    return Err(no(&format!("${v}"), "a variable Dossier cannot check; write the path out instead"));
                }
            }
        }
        Ok(())
    }

    fn starts_with_defined_var(&self, text: &str) -> bool {
        let Some(rest) = text.strip_prefix('$') else { return false };
        let rest = rest.strip_prefix('{').unwrap_or(rest);
        let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        !name.is_empty() && self.defined.contains(&name)
    }

    /// Resolve one candidate path (globs reduced to their literal folder).
    fn candidate(&self, raw: &str, access: Access, cwd: &Path) -> Result<(), Denial> {
        let simplified = unbrace_vars(raw.trim_end_matches([',', ';']));
        let raw = simplified.as_str();
        let checked = if raw.contains(['*', '?', '[', '{']) {
            let (base, tail_dotdot) = pg::glob_base(raw);
            if tail_dotdot {
                return Err(no(&pg::display(raw, self.roots), "a pattern that walks up with .. after a wildcard"));
            }
            if base.is_empty() { ".".to_string() } else { base }
        } else {
            raw.to_string()
        };
        match pg::check_path(&checked, access, self.roots, cwd) {
            Verdict::Allow => Ok(()),
            Verdict::Deny(d) => Err(no(&pg::display(raw, self.roots), &d.reason)),
        }
    }

    fn place_of_cwd(&self) -> Place {
        pg::place(&self.cwd, self.roots)
    }
}

#[cfg(test)]
#[path = "path_guard_bash_tests.rs"]
mod tests;
