//! Tests for `path_guard_shell`.

use super::*;

fn words(src: &str) -> Vec<String> {
    lex(src)
        .unwrap()
        .toks
        .into_iter()
        .map(|t| match t {
            Tok::Word(w) => w.text,
            Tok::Op(o) => format!("<{o}>"),
        })
        .collect()
}

#[test]
fn quotes_escapes_and_operators() {
    assert_eq!(words("cat 'a b' \"c d\" e\\ f"), ["cat", "a b", "c d", "e f"]);
    assert_eq!(words("a&&b||c;d|e&"), ["a", "<&&>", "b", "<||>", "c", "<;>", "d", "<|>", "e", "<&>"]);
    assert_eq!(words("echo hi>out 2>&1 <in"), ["echo", "hi", "<>>", "out", "<>&>", "1", "<<>", "in"]);
    assert_eq!(words("ls 2>/dev/null"), ["ls", "<>>", "/dev/null"]);
    assert_eq!(words("x &>> log"), ["x", "<&>>>", "log"]);
    assert_eq!(words("echo a # comment ~/x"), ["echo", "a"]);
    assert_eq!(words("echo a#b"), ["echo", "a#b"]);
}

#[test]
fn substitutions_are_lifted_out() {
    let l = lex("echo \"$(cat ~/.zshrc)\" `ls /` <(cat /etc/hosts)").unwrap();
    assert_eq!(l.substs, ["cat ~/.zshrc", "ls /", "cat /etc/hosts"]);
    let l = lex("x $(echo $(pwd))").unwrap();
    assert_eq!(l.substs, ["echo $(pwd)"]);
}

#[test]
fn variables_are_recorded() {
    let l = lex("cat $HOME/x \"${TMPDIR:-/tmp}\" '$NOT' $1").unwrap();
    let vars: Vec<Vec<String>> = l.toks.iter().filter_map(|t| if let Tok::Word(w) = t { Some(w.vars.clone()) } else { None }).collect();
    assert_eq!(vars, vec![vec![], vec!["HOME".to_string()], vec!["TMPDIR".to_string()], vec![], vec![]]);
}

#[test]
fn heredoc_bodies_are_skipped() {
    let src = "git commit -m \"$(cat <<'EOF'\nfix: read ~/.zshrc and ../x\nEOF\n)\" && ls";
    let l = lex(src).unwrap();
    assert_eq!(l.substs.len(), 1);
    let inner = lex(&l.substs[0]).unwrap();
    let w: Vec<String> = inner.toks.iter().filter_map(|t| if let Tok::Word(w) = t { Some(w.text.clone()) } else { None }).collect();
    assert_eq!(w, ["cat", "EOF"]);
    let apostrophe = lex("git commit -m \"$(cat <<'EOF'\nDon't break (really\nEOF\n)\"").unwrap();
    assert_eq!(apostrophe.substs.len(), 1);
    assert!(apostrophe.substs[0].contains("Don't break (really"));
    assert_eq!(words("cat <<-END > f\n\tbody /etc\n\tEND\nls"), ["cat", "<<<->", "END", "<>>", "f", "<;>", "ls"]);
}

#[test]
fn errors_are_reported() {
    assert!(lex("echo 'open").is_err());
    assert!(lex("echo \"open").is_err());
    assert!(lex("echo $(open").is_err());
    assert!(lex("echo `open").is_err());
}
