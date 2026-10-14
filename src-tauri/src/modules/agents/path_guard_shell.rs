//! A small, conservative shell lexer for the path guard. It splits a Bash
//! command into words and operators the way POSIX sh would for the cases
//! agents use (quotes, escapes, `&&`, `;`, `|`, redirections, here-docs),
//! and lifts out command and process substitutions so they can be checked
//! as commands of their own. It never runs or expands anything.

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Word {
    /// Text with quotes removed; `$VAR` and `$(…)` are kept literally.
    pub text: String,
    /// Variables expanded in this word (outside single quotes).
    pub vars: Vec<String>,
    /// The word contained a command or process substitution.
    pub subst: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tok {
    Word(Word),
    /// `&&`, `||`, `;`, `|`, `&`, `(`, `)`, or a redirection such as `>`, `>>`, `<`, `<<`, `<<<`, `>&`.
    Op(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Lexed {
    pub toks: Vec<Tok>,
    /// Inner text of every `$(…)`, `` `…` ``, `<(…)` and `>(…)`.
    pub substs: Vec<String>,
}

const OPS: &[&str] = &["&>>", "<<<", "<<-", "&&", "||", ";;", "|&", ">>", ">|", ">&", "<&", "<>", "<<", "&>", ";", "|", "&", "(", ")", ">", "<"];

struct Lexer {
    s: Vec<char>,
    i: usize,
    out: Lexed,
    cur: Option<Word>,
    /// Here-doc delimiters waiting for the end of the line (delimiter, strip tabs).
    heredocs: Vec<(String, bool)>,
    want_delim: Option<bool>,
}

/// Lex a command. Errors are short sentences (unterminated quote, unbalanced `$(`).
pub fn lex(src: &str) -> Result<Lexed, String> {
    let mut lx = Lexer { s: src.chars().collect(), i: 0, out: Lexed::default(), cur: None, heredocs: Vec::new(), want_delim: None };
    while lx.i < lx.s.len() {
        lx.step()?;
    }
    lx.end_word();
    Ok(lx.out)
}

impl Lexer {
    fn peek(&self, off: usize) -> Option<char> {
        self.s.get(self.i + off).copied()
    }

    fn word(&mut self) -> &mut Word {
        self.cur.get_or_insert_with(Word::default)
    }

    fn end_word(&mut self) {
        if let Some(w) = self.cur.take() {
            if let Some(strip) = self.want_delim.take() {
                self.heredocs.push((w.text.clone(), strip));
            }
            self.out.toks.push(Tok::Word(w));
        }
    }

    fn step(&mut self) -> Result<(), String> {
        let c = self.s[self.i];
        match c {
            ' ' | '\t' => {
                self.end_word();
                self.i += 1;
            }
            '\n' => {
                self.end_word();
                self.out.toks.push(Tok::Op(";".into()));
                self.i += 1;
                self.skip_heredoc_bodies();
            }
            '#' if self.cur.is_none() => {
                while self.i < self.s.len() && self.s[self.i] != '\n' {
                    self.i += 1;
                }
            }
            '\'' => self.single_quoted()?,
            '"' => self.double_quoted()?,
            '\\' => {
                if let Some(n) = self.peek(1) {
                    if n != '\n' {
                        self.word().text.push(n);
                    }
                }
                self.i += 2;
            }
            '`' => self.backtick()?,
            '$' => self.dollar()?,
            '<' | '>' if self.cur.is_none() && self.peek(1) == Some('(') => {
                self.i += 2;
                let inner = self.until_close_paren()?;
                self.out.substs.push(inner);
                self.word().subst = true;
                self.word().text.push_str("<(…)");
            }
            _ if self.at_op().is_some() => self.op(),
            _ => {
                self.word().text.push(c);
                self.i += 1;
            }
        }
        Ok(())
    }

    fn at_op(&self) -> Option<&'static str> {
        OPS.iter().copied().find(|op| op.chars().enumerate().all(|(k, ch)| self.peek(k) == Some(ch)))
    }

    fn op(&mut self) {
        let Some(op) = self.at_op() else { return };
        // `2>`, `1>>`: a numeric word right before a redirection is its fd.
        let is_redirect = op.contains('>') || op.contains('<');
        if is_redirect && self.cur.as_ref().is_some_and(|w| !w.text.is_empty() && w.text.chars().all(|c| c.is_ascii_digit())) {
            self.cur = None;
        }
        self.end_word();
        self.i += op.chars().count();
        if op == "<<" || op == "<<-" {
            self.want_delim = Some(op == "<<-");
        }
        self.out.toks.push(Tok::Op(op.to_string()));
    }

    fn single_quoted(&mut self) -> Result<(), String> {
        self.i += 1;
        self.word();
        while let Some(c) = self.peek(0) {
            self.i += 1;
            if c == '\'' {
                return Ok(());
            }
            self.word().text.push(c);
        }
        Err("an unterminated single quote".into())
    }

    fn double_quoted(&mut self) -> Result<(), String> {
        self.i += 1;
        self.word();
        while let Some(c) = self.peek(0) {
            match c {
                '"' => {
                    self.i += 1;
                    return Ok(());
                }
                '\\' => {
                    let n = self.peek(1).unwrap_or('\\');
                    if !matches!(n, '$' | '`' | '"' | '\\' | '\n') {
                        self.word().text.push('\\');
                    }
                    if n != '\n' {
                        self.word().text.push(n);
                    }
                    self.i += 2;
                }
                '$' => self.dollar()?,
                '`' => self.backtick()?,
                _ => {
                    self.word().text.push(c);
                    self.i += 1;
                }
            }
        }
        Err("an unterminated double quote".into())
    }

    fn backtick(&mut self) -> Result<(), String> {
        self.i += 1;
        let mut inner = String::new();
        while let Some(c) = self.peek(0) {
            self.i += 1;
            match c {
                '`' => {
                    self.out.substs.push(inner);
                    self.word().subst = true;
                    self.word().text.push_str("`…`");
                    return Ok(());
                }
                '\\' => {
                    if let Some(n) = self.peek(0) {
                        inner.push(n);
                        self.i += 1;
                    }
                }
                _ => inner.push(c),
            }
        }
        Err("an unterminated backtick".into())
    }

    /// `$(…)`, `$((…))`, `${NAME…}`, `$NAME` or a special parameter.
    fn dollar(&mut self) -> Result<(), String> {
        match self.peek(1) {
            Some('(') => {
                self.i += 2;
                let inner = self.until_close_paren()?;
                self.out.substs.push(inner);
                self.word().subst = true;
                self.word().text.push_str("$(…)");
            }
            Some('{') => {
                let start = self.i;
                while self.peek(0).is_some_and(|c| c != '}') {
                    self.i += 1;
                }
                if self.peek(0).is_none() {
                    return Err("an unterminated ${".into());
                }
                self.i += 1;
                let text: String = self.s[start..self.i].iter().collect();
                let name: String = text[2..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                self.word().vars.push(if name.is_empty() { text[2..text.len() - 1].to_string() } else { name });
                self.word().text.push_str(&text);
            }
            Some(c) if c.is_ascii_alphabetic() || c == '_' => {
                self.i += 1;
                let start = self.i;
                while self.peek(0).is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
                    self.i += 1;
                }
                let name: String = self.s[start..self.i].iter().collect();
                self.word().text.push('$');
                self.word().text.push_str(&name);
                self.word().vars.push(name);
            }
            Some(c) if "?#@*$!-0123456789".contains(c) => {
                self.word().text.push('$');
                self.word().text.push(c);
                self.i += 2;
            }
            _ => {
                self.word().text.push('$');
                self.i += 1;
            }
        }
        Ok(())
    }

    /// Read up to the `)` matching an already consumed `(`, honouring quotes
    /// and here-docs (a commit message may hold an unmatched `'` or `)`).
    fn until_close_paren(&mut self) -> Result<String, String> {
        let mut depth = 1usize;
        let mut inner = String::new();
        let mut quote: Option<char> = None;
        let mut pending: Vec<(String, bool)> = Vec::new();
        while let Some(c) = self.peek(0) {
            self.i += 1;
            match (quote, c) {
                (Some(q), _) if c == q => quote = None,
                (Some('"'), '\\') | (None, '\\') => {
                    inner.push(c);
                    if let Some(n) = self.peek(0) {
                        inner.push(n);
                        self.i += 1;
                    }
                    continue;
                }
                (Some(_), _) => {}
                (None, '\'' | '"') => quote = Some(c),
                (None, '<') if self.peek(0) == Some('<') && self.peek(1) != Some('<') => {
                    inner.push_str("<<");
                    self.i += 1;
                    pending.push(self.heredoc_delim(&mut inner));
                    continue;
                }
                (None, '\n') if !pending.is_empty() => {
                    inner.push('\n');
                    for (delim, strip) in std::mem::take(&mut pending) {
                        self.copy_heredoc_body(&delim, strip, &mut inner);
                    }
                    continue;
                }
                (None, '(') => depth += 1,
                (None, ')') => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(inner);
                    }
                }
                _ => {}
            }
            inner.push(c);
        }
        Err("an unbalanced $( or <(".into())
    }

    /// After `<<` inside a substitution: copy `-`, blanks and the delimiter
    /// word to `inner` and return the bare delimiter.
    fn heredoc_delim(&mut self, inner: &mut String) -> (String, bool) {
        let strip = self.peek(0) == Some('-');
        while let Some(c) = self.peek(0).filter(|c| *c == '-' || *c == ' ' || *c == '\t') {
            inner.push(c);
            self.i += 1;
        }
        let mut delim = String::new();
        while let Some(c) = self.peek(0) {
            if c.is_whitespace() || ";|&<>()".contains(c) {
                break;
            }
            inner.push(c);
            self.i += 1;
            if c != '\'' && c != '"' && c != '\\' {
                delim.push(c);
            }
        }
        (delim, strip)
    }

    /// Copy here-doc body lines verbatim up to and including the delimiter line.
    fn copy_heredoc_body(&mut self, delim: &str, strip_tabs: bool, inner: &mut String) {
        while self.i < self.s.len() {
            let start = self.i;
            while self.i < self.s.len() && self.s[self.i] != '\n' {
                self.i += 1;
            }
            let line: String = self.s[start..self.i].iter().collect();
            self.i = (self.i + 1).min(self.s.len());
            inner.push_str(&line);
            inner.push('\n');
            let bare = if strip_tabs { line.trim_start_matches('\t') } else { line.as_str() };
            if bare == delim {
                return;
            }
        }
    }

    /// After a newline, skip the bodies of pending here-docs: they are data.
    fn skip_heredoc_bodies(&mut self) {
        let pending = std::mem::take(&mut self.heredocs);
        for (delim, strip_tabs) in pending {
            while self.i < self.s.len() {
                let start = self.i;
                while self.i < self.s.len() && self.s[self.i] != '\n' {
                    self.i += 1;
                }
                let line: String = self.s[start..self.i].iter().collect();
                self.i = (self.i + 1).min(self.s.len());
                let line = if strip_tabs { line.trim_start_matches('\t') } else { line.as_str() };
                if line == delim {
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "path_guard_shell_tests.rs"]
mod tests;
