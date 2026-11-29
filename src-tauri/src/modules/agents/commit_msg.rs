//! Pure parts of the Commit button: the diff the model reads (capped), the
//! instructions, and the cleanup every message goes through, the model's
//! and the owner's edited one alike: a conventional `type: description`
//! subject, a short body, and no attribution lines.

pub const SYSTEM: &str = "You write git commit messages for a repository from a diff. Reply with the commit message only: a subject line in the conventional commit format `type: description` or `type(scope): description`, where type is one of feat, fix, refactor, docs, test, chore, perf, ci, build, style; the description is lower case, in the imperative mood, at most 72 characters in all, with no full stop. Then, when the change needs it, a blank line and a short body of one to four plain sentences or hyphen bullets saying what changed and why. No code fences, no quotes, no 'Commit message:' label, and no Co-Authored-By, Signed-off-by or 'Generated with' lines.";

/// Bytes of `git diff --stat` plus hunks the model reads at most.
pub const DIFF_BUDGET: usize = 12 * 1024;
const SUBJECT_MAX: usize = 72;
const BODY_MAX: usize = 1_500;
pub const TYPES: &[&str] = &["feat", "fix", "refactor", "docs", "test", "chore", "perf", "ci", "build", "style", "revert"];

fn cut_bytes(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// The stat first (it always fits the picture), then as many hunks as the
/// budget leaves, with a note when they were cut.
pub fn diff_for_model(stat: &str, patch: &str, budget: usize) -> String {
    let stat = cut_bytes(stat.trim_end(), budget / 3);
    let left = budget.saturating_sub(stat.len() + 2);
    let patch = patch.trim_end();
    let body = cut_bytes(patch, left);
    let note = if body.len() < patch.len() { "\n… (diff cut; the stat above lists every file)" } else { "" };
    format!("{stat}\n\n{body}{note}")
}

/// What the model reads: the thread's task title and the capped diff.
pub fn facts(thread_title: &str, diff: &str) -> String {
    format!("The change was made for this task: {}\n\nThe diff to commit:\n{diff}", thread_title.trim())
}

fn is_attribution(line: &str) -> bool {
    let l = line.trim().to_lowercase();
    l.starts_with("co-authored-by:")
        || l.starts_with("signed-off-by:")
        || l.starts_with("assisted-by:")
        || l.starts_with("generated-by:")
        || (l.contains("generated with") && l.contains("claude"))
        || l.starts_with('🤖')
        || l.contains("noreply@anthropic.com")
        || l.contains("claude.ai/code")
        || l.contains("claude.com/claude-code")
}

/// `type(scope)!: description` → (type, rest after the colon) when the type
/// is a known one, matched case-insensitively.
fn split_type(subject: &str) -> Option<(String, String, String)> {
    let (head, rest) = subject.split_once(':')?;
    let head = head.trim();
    let (ty, scope) = match head.split_once('(') {
        Some((t, s)) => (t, format!("({}", s)),
        None => (head.trim_end_matches('!'), if head.ends_with('!') { "!".to_string() } else { String::new() }),
    };
    let ty = ty.trim().to_lowercase();
    let scope_ok = scope.is_empty() || scope == "!" || (scope.starts_with('(') && (scope.ends_with(')') || scope.ends_with(")!")) && !scope.contains(' '));
    if !TYPES.contains(&ty.as_str()) || !scope_ok {
        return None;
    }
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    Some((ty, scope, rest.to_string()))
}

fn cap_subject(s: &str) -> String {
    if s.chars().count() <= SUBJECT_MAX {
        return s.to_string();
    }
    let mut out = String::new();
    for w in s.split_whitespace() {
        let sep = usize::from(!out.is_empty());
        if out.chars().count() + sep + w.chars().count() > SUBJECT_MAX {
            break;
        }
        if sep == 1 {
            out.push(' ');
        }
        out.push_str(w);
    }
    if out.is_empty() { s.chars().take(SUBJECT_MAX).collect() } else { out }
}

/// A commit message fit to commit: code fences, labels, wrapping quotes and
/// attribution lines removed; the subject in `type: description` form (a
/// subject without a known type gets `chore: `), at most 72 characters and
/// without a closing full stop; one blank line before a short body. Empty
/// when nothing usable is left.
pub fn clean(text: &str) -> String {
    const WRAP: &[char] = &['"', '\'', '`', '“', '”', '‘', '’', '*'];
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| !l.trim_start().starts_with("```"))
        .filter(|l| !is_attribution(l))
        .collect();
    let Some(first) = lines.iter().position(|l| !l.trim().is_empty()) else { return String::new() };
    let mut subject = lines[first].trim().trim_matches(|c: char| WRAP.contains(&c) || c.is_whitespace()).to_string();
    for label in ["commit message:", "subject:", "message:"] {
        if subject.get(..label.len()).is_some_and(|p| p.eq_ignore_ascii_case(label)) {
            subject = subject[label.len()..].trim().trim_matches(|c: char| WRAP.contains(&c) || c.is_whitespace()).to_string();
        }
    }
    if subject.is_empty() {
        return String::new();
    }
    let subject = match split_type(&subject) {
        Some((ty, scope, rest)) => format!("{ty}{scope}: {rest}"),
        None => format!("chore: {subject}"),
    };
    let subject = cap_subject(subject.trim_end_matches(|c: char| c == '.' || c.is_whitespace()));
    let mut body = String::new();
    let mut blank = false;
    for l in &lines[first + 1..] {
        let l = l.trim_end();
        if l.trim().is_empty() {
            blank = !body.is_empty();
            continue;
        }
        if blank {
            body.push('\n');
            blank = false;
        }
        if !body.is_empty() {
            body.push('\n');
        }
        body.push_str(l);
    }
    let body = crate::core::text::truncate_chars(body.trim(), BODY_MAX);
    if body.is_empty() { subject } else { format!("{subject}\n\n{body}") }
}

/// The message offered when the model is unavailable.
pub fn fallback(files: &[String]) -> String {
    match files {
        [one] => format!("chore: update {one}"),
        _ => format!("chore: update {} files", files.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attribution_and_fences_are_stripped() {
        let raw = "```\nfeat(agents): add a commit button\n\nWrites the message with the model.\n\nCo-Authored-By: Claude <noreply@anthropic.com>\n🤖 Generated with [Claude Code](https://claude.ai/code)\n```";
        assert_eq!(clean(raw), "feat(agents): add a commit button\n\nWrites the message with the model.");
        assert_eq!(clean("fix: x\n\nSigned-off-by: Someone <a@b>"), "fix: x");
        assert_eq!(clean("chore: bindings\n\nBindings are generated with specta."), "chore: bindings\n\nBindings are generated with specta.");
    }

    #[test]
    fn the_subject_gets_a_type() {
        assert_eq!(clean("Add dark mode toggle."), "chore: Add dark mode toggle");
        assert_eq!(clean("Feat: add login"), "feat: add login");
        assert_eq!(clean("feat!: drop node 16"), "feat!: drop node 16");
        assert_eq!(clean("Commit message: \"fix(ci): pin the action\""), "fix(ci): pin the action");
        assert_eq!(clean("wip: stuff"), "chore: wip: stuff", "unknown types are not types");
        assert_eq!(clean("feat:"), "chore: feat:", "a type with no description is not a subject");
        assert_eq!(clean("   \n\n"), "");
        assert_eq!(clean("```\n```"), "");
    }

    #[test]
    fn long_subjects_and_bodies_are_capped() {
        let long = format!("fix: {}", "word ".repeat(40));
        let c = clean(&long);
        assert!(c.chars().count() <= 72 && c.starts_with("fix: word"), "{c}");
        let body = clean(&format!("docs: x\n\n{}", "b".repeat(5_000)));
        assert!(body.len() < 1_700);
    }

    #[test]
    fn body_keeps_one_blank_line_between_paragraphs() {
        assert_eq!(clean("refactor: split\n\n\n- one\n- two\n\n\n\nWhy: smaller files.\n"), "refactor: split\n\n- one\n- two\n\nWhy: smaller files.");
    }

    #[test]
    fn cleaning_twice_changes_nothing() {
        for raw in ["feat(ui): a\n\nbody", "Add thing", "fix: y."] {
            let once = clean(raw);
            assert_eq!(clean(&once), once);
        }
    }

    #[test]
    fn the_diff_is_capped() {
        let stat = " a.rs | 2 +-\n 1 file changed";
        let patch = "x".repeat(50_000);
        let d = diff_for_model(stat, &patch, DIFF_BUDGET);
        assert!(d.len() <= DIFF_BUDGET + 80, "{}", d.len());
        assert!(d.starts_with(" a.rs | 2 +-") && d.contains("diff cut"));
        let small = diff_for_model(stat, "+ok", DIFF_BUDGET);
        assert!(!small.contains("diff cut") && small.ends_with("+ok"));
        let multibyte = diff_for_model("", &"é".repeat(20_000), 101);
        assert!(multibyte.len() <= 101 + 80);
    }

    #[test]
    fn fallback_names_the_change() {
        assert_eq!(fallback(&["src/a.rs".into()]), "chore: update src/a.rs");
        assert_eq!(fallback(&["a".into(), "b".into()]), "chore: update 2 files");
    }
}
