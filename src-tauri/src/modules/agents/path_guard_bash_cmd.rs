//! Per-command rules of the Bash path check: redirections, wrappers, `cd`,
//! git, nested shells and argument words. See `path_guard_bash`.

use std::path::{Path, PathBuf};

use super::super::path_guard::{self as pg, Access, Denial, Place};
use super::super::path_guard_shell::Word;
use super::{
    assignment_name, check_depth, is_message_flag, no, read_only, Shell, Simple, BIN_DIRS, CLOSERS, CODE_FLAGS, COPIERS, DENIED,
    INTERPRETERS, KEYWORDS, SHELLS,
};

const WRAPPERS: &[&str] = &["env", "command", "builtin", "exec", "nohup", "nice", "timeout", "xargs", "stdbuf", "time"];
/// Wrapper options that take a value as the next word.
const WRAPPER_VALUE_OPTS: &[&str] = &["-u", "-n", "-I", "-P", "-L", "-s", "-d", "-E", "-k", "--signal", "--kill-after"];
const URL_DELIMS: &[char] = &['=', ':', '\'', '"', '(', ',', '@', ' ', '\t', '<', '>'];
const CANDIDATE_END: &[char] = &[' ', '\t', '\'', '"', ')', ',', ';', '|', '<', '>', '\n'];

impl Shell<'_> {
    pub(super) fn simple(&mut self, s: &Simple<'_>) -> Result<(), Denial> {
        self.redirects(s)?;
        let words = self.strip_prefix_words(&s.words)?;
        let Some((first, args)) = words.split_first() else { return Ok(()) };
        if CLOSERS.contains(&first.text.as_str()) {
            return Ok(());
        }
        if matches!(first.text.as_str(), "for" | "select" | "case") {
            return self.args(first.text.as_str(), args.get(1..).unwrap_or(&[]), Access::Read, &self.cwd.clone());
        }
        let name = self.command_name(first)?;
        if DENIED.contains(&name.as_str()) {
            return Err(no(&name, "not allowed for agents because it reaches outside the worktree"));
        }
        if name == "eval" {
            return Err(no("eval", "text Dossier cannot check; run the command directly"));
        }
        match name.as_str() {
            "cd" | "pushd" => self.cd(&name, args),
            "popd" => Ok(()),
            "git" => self.git(args),
            n if SHELLS.contains(&n) => self.nested_shell(args),
            n => {
                self.require_cwd(n, args)?;
                let access = if read_only(n, args) { Access::Read } else { Access::Write };
                self.args(n, args, access, &self.cwd.clone())
            }
        }
    }

    fn redirects(&self, s: &Simple<'_>) -> Result<(), Denial> {
        for (op, target) in &s.redirects {
            if matches!(*op, "<<" | "<<-" | "<<<") {
                continue;
            }
            let Some(t) = target else { return Err(no(op, "a redirection without a target")) };
            if matches!(*op, ">&" | "<&") && (t.text == "-" || t.text.chars().all(|c| c.is_ascii_digit())) {
                continue;
            }
            if self.starts_with_defined_var(&t.text) {
                continue;
            }
            let access = if *op == "<" { Access::Read } else { Access::Write };
            self.candidate(&t.text, access, &self.cwd)?;
        }
        Ok(())
    }

    /// Drop keywords, leading assignments and wrappers such as `env` or `xargs`.
    fn strip_prefix_words<'w>(&self, words: &[&'w Word]) -> Result<Vec<&'w Word>, Denial> {
        let mut i = 0;
        while let Some(w) = words.get(i) {
            let t = w.text.as_str();
            if KEYWORDS.contains(&t) {
                i += 1;
            } else if let Some(name) = assignment_name(t) {
                // A value from `$(…)` is never "defined", so later uses of it are refused.
                if !w.subst {
                    self.word(&t[name.len() + 1..], Access::Read, &self.cwd)?;
                }
                i += 1;
            } else if WRAPPERS.contains(&t) {
                i += 1;
                while let Some(opt) = words.get(i).map(|w| w.text.as_str()).filter(|o| o.starts_with('-') || assignment_name(o).is_some()) {
                    if let Some(name) = assignment_name(opt) {
                        self.word(&opt[name.len() + 1..], Access::Read, &self.cwd)?;
                    } else if matches!(opt, "-C" | "--chdir") {
                        let dir = words.get(i + 1).map(|w| w.text.as_str()).unwrap_or("");
                        self.candidate(dir, Access::Write, &self.cwd)?;
                    }
                    i += if WRAPPER_VALUE_OPTS.contains(&opt) || matches!(opt, "-C" | "--chdir") { 2 } else { 1 };
                }
                if t == "timeout" && words.get(i).is_some_and(|w| w.text.starts_with(|c: char| c.is_ascii_digit())) {
                    i += 1;
                }
            } else {
                break;
            }
        }
        Ok(words.get(i..).unwrap_or(&[]).to_vec())
    }

    /// The command's name; an absolute command path must live in a system bin folder or the roots.
    fn command_name(&self, first: &Word) -> Result<String, Denial> {
        let t = first.text.as_str();
        if !t.contains('/') {
            return Ok(t.to_string());
        }
        let parent = Path::new(t).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        if !(t.starts_with('/') && BIN_DIRS.contains(&parent.as_str())) {
            self.candidate(t, Access::Read, &self.cwd)?;
        }
        Ok(Path::new(t).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default())
    }

    /// Commands run from the original checkout must be read-only; from anywhere else, nothing runs.
    fn require_cwd(&self, name: &str, args: &[&Word]) -> Result<(), Denial> {
        let shown = pg::display(&self.cwd.to_string_lossy(), self.roots);
        match self.place_of_cwd() {
            Place::Worktree => Ok(()),
            Place::Origin if read_only(name, args) => Ok(()),
            Place::Origin => Err(no(&format!("{name} in {shown}"), pg::READ_ONLY)),
            Place::Outside => Err(no(&shown, "the shell's current folder, which is outside the worktree; cd into the worktree first")),
        }
    }

    fn cd(&mut self, name: &str, args: &[&Word]) -> Result<(), Denial> {
        let target = args.iter().find(|w| !w.text.starts_with('-') || w.text == "-");
        let Some(t) = target else { return Err(no(name, "the home folder, which is outside the worktree")) };
        if t.text == "-" || self.starts_with_defined_var(&t.text) || t.subst {
            return Err(no(&format!("{name} {}", t.text), "a folder Dossier cannot check; cd to a written-out path"));
        }
        self.candidate(&t.text, Access::Read, &self.cwd)?;
        if let Some(p) = pg::expand(&t.text, self.roots, &self.cwd) {
            self.cwd = pg::canonical(&p);
        }
        Ok(())
    }

    fn git(&mut self, args: &[&Word]) -> Result<(), Denial> {
        let mut dir = self.cwd.clone();
        let mut i = 0;
        let mut dirs: Vec<PathBuf> = vec![self.cwd.clone()];
        while let Some(w) = args.get(i).filter(|w| w.text.starts_with('-')) {
            let t = w.text.as_str();
            let value = match t {
                "-C" | "--git-dir" | "--work-tree" => args.get(i + 1).map(|v| v.text.as_str()),
                _ => t.strip_prefix("--git-dir=").or_else(|| t.strip_prefix("--work-tree=")),
            };
            if let Some(v) = value {
                self.candidate(v, Access::Read, &dir)?;
                let resolved = pg::expand(v, self.roots, &dir).map(|p| pg::canonical(&p)).unwrap_or_else(|| dir.clone());
                if t == "-C" {
                    dir = resolved.clone();
                    dirs[0] = resolved;
                } else {
                    dirs.push(resolved);
                }
            }
            i += if matches!(t, "-C" | "-c" | "--git-dir" | "--work-tree") { 2 } else { 1 };
        }
        let rest = args.get(i..).unwrap_or(&[]);
        let read = read_only("git", rest);
        if !read && dirs.iter().any(|d| pg::place(d, self.roots) == Place::Origin) {
            return Err(no(&format!("git {}", rest.first().map(|w| w.text.as_str()).unwrap_or("")), pg::READ_ONLY));
        }
        if pg::place(&dir, self.roots) == Place::Outside {
            return Err(no(&pg::display(&dir.to_string_lossy(), self.roots), pg::OUTSIDE));
        }
        self.args("git", rest, if read { Access::Read } else { Access::Write }, &dir)
    }

    /// `bash -c '…'` is checked as a command of its own; other words are script paths.
    fn nested_shell(&mut self, args: &[&Word]) -> Result<(), Denial> {
        let flag = args.iter().position(|w| w.text.starts_with('-') && !w.text.starts_with("--") && w.text.contains('c'));
        match flag {
            Some(i) => {
                let script = args.get(i + 1).map(|w| w.text.as_str()).unwrap_or("");
                check_depth(script, self.roots, &self.cwd, self.depth + 1)
            }
            None => {
                self.require_cwd("sh", args)?;
                self.args("sh", args, Access::Write, &self.cwd.clone())
            }
        }
    }

    /// Check argument words. Message values (`-m`, `--title`…) are text, not paths.
    fn args(&self, name: &str, args: &[&Word], access: Access, cwd: &Path) -> Result<(), Denial> {
        if name == "tr" {
            return Ok(()); // character sets, never paths
        }
        let last_positional = args.iter().rposition(|w| !w.text.starts_with('-'));
        let mut skip_next = false;
        for (i, w) in args.iter().enumerate() {
            let prev = if i > 0 { args[i - 1].text.as_str() } else { "" };
            if std::mem::take(&mut skip_next) {
                continue;
            }
            if is_message_flag(&w.text) {
                skip_next = true;
                continue;
            }
            if MESSAGE_FLAGS_EQ.iter().any(|f| w.text.starts_with(f)) {
                continue;
            }
            if w.subst && matches!(name, "echo" | "printf") {
                continue;
            }
            if INTERPRETERS.contains(&name) && CODE_FLAGS.contains(&prev) {
                self.inline_code(&w.text, cwd)?;
                continue;
            }
            let this_access = if COPIERS.contains(&name) && Some(i) != last_positional { Access::Read } else { access };
            self.word(&w.text, this_access, cwd)?;
        }
        Ok(())
    }

    fn inline_code(&self, code: &str, cwd: &Path) -> Result<(), Denial> {
        if code.contains("../") || code.contains("/..") || code.contains("'..'") || code.contains("\"..\"") {
            return Err(no("inline code", "code that walks up with .., which Dossier cannot check"));
        }
        self.embedded(code, Access::Write, cwd)
    }

    /// One argument word: a path, an option value, a URL or free text.
    pub(super) fn word(&self, t: &str, access: Access, cwd: &Path) -> Result<(), Denial> {
        if t.is_empty() || t == "-" || t == "--" || self.starts_with_defined_var(t) || is_special_param(t) {
            return Ok(());
        }
        if let Some((scheme, _)) = t.split_once("://").filter(|(s, _)| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))) {
            return if scheme.eq_ignore_ascii_case("file") { Err(no(t, "a file:// URL, which reads files directly")) } else { Ok(()) };
        }
        if t.to_ascii_lowercase().contains("file:/") {
            return Err(no(t, "a file: URL, which reads files directly"));
        }
        // `if=/etc/hosts`, `DESTDIR=/x`, `export X=~/y`: the value is what matters.
        if let Some((_, value)) = t.split_once('=').filter(|(k, _)| !k.is_empty() && !k.starts_with('-') && !k.contains('/') && !k.contains(char::is_whitespace)) {
            return self.word(value, access, cwd);
        }
        if let Some(value) = option_value(t) {
            return if path_like(value) { self.candidate(value, access, cwd) } else { self.embedded(value, access, cwd) };
        }
        if t.starts_with('-') {
            return self.embedded(t, access, cwd);
        }
        let bare = t.strip_prefix('@').filter(|r| path_like(r)).unwrap_or(t);
        if path_like(bare) || (!bare.contains(char::is_whitespace) && cwd.join(bare).symlink_metadata().is_ok()) {
            return self.candidate(bare, access, cwd);
        }
        self.embedded(t, access, cwd)
    }

    /// Absolute and `~` paths inside free text (`--out=/x`, `open('/etc/hosts')`).
    fn embedded(&self, t: &str, access: Access, cwd: &Path) -> Result<(), Denial> {
        let chars: Vec<char> = t.chars().collect();
        for i in 0..chars.len() {
            let starts = chars[i] == '/' || (chars[i] == '~' && matches!(chars.get(i + 1), None | Some('/')));
            let delimited = i == 0 || URL_DELIMS.contains(&chars[i - 1]);
            let url = i > 0 && chars[i - 1] == ':' && chars.get(i + 1) == Some(&'/');
            if !starts || !delimited || url {
                continue;
            }
            let cand: String = chars[i..].iter().take_while(|c| !CANDIDATE_END.contains(c)).collect();
            // A lone `/` inside text is a separator (`split('/')`), not the root folder.
            if cand != "/" {
                self.candidate(&cand, access, cwd)?;
            }
        }
        Ok(())
    }
}

const MESSAGE_FLAGS_EQ: &[&str] = &["--message=", "--title=", "--body=", "--notes=", "--subject="];

/// `$?`, `$1`, `$@`…: shell parameters, never paths.
fn is_special_param(t: &str) -> bool {
    let mut c = t.chars();
    c.next() == Some('$') && c.next().is_some_and(|n| "?#@*$!-0123456789".contains(n)) && c.next().is_none()
}

/// `--prefix=/x` → `/x`; `-I/usr/include` → `/usr/include`.
fn option_value(t: &str) -> Option<&str> {
    if t.starts_with("--") {
        return t.split_once('=').map(|(_, v)| v);
    }
    let rest = t.strip_prefix('-')?;
    let mut chars = rest.chars();
    chars.next().filter(|c| c.is_ascii_alphabetic())?;
    let value = chars.as_str();
    // `-d/` (cut) and `-F/` (awk) are separators, not the root folder.
    (value.len() > 1 && value.starts_with(['/', '~', '.'])).then_some(value)
}

/// Words that name a path: absolute, home-relative, dot-relative, variable-led, or containing `/`.
fn path_like(t: &str) -> bool {
    t.starts_with(['/', '~', '$', '.']) || (t.contains('/') && !t.contains(char::is_whitespace))
}
