//! The repo's Claude Code commands and skills for the composer's `/` menu,
//! read from the thread's worktree: `.claude/commands/*.md` (one folder
//! deep too) and `.claude/skills/*/SKILL.md`. Only names and descriptions
//! are read; every file must resolve inside the worktree, so a symlink out
//! of it is skipped.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::core::error::{AppError, AppResult};

/// Entries returned at most.
pub const MAX_ENTRIES: usize = 200;
/// Bytes read from each file (frontmatter sits at the top).
const MAX_READ: usize = 16 * 1024;
const MAX_DESCRIPTION: usize = 200;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum SlashKind {
    Command,
    Skill,
}

#[derive(Serialize, Clone, Debug, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SlashCommand {
    /// Without the slash.
    pub name: String,
    pub description: String,
    pub kind: SlashKind,
}

/// A name Claude Code would offer: letters, digits, `-`, `_`, `.`, `:`; 1–64 characters.
pub fn valid_name(n: &str) -> bool {
    let mut chars = n.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphanumeric())
        && n.len() <= 64
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
}

fn unquote(v: &str) -> &str {
    let v = v.trim();
    v.strip_prefix('"').and_then(|s| s.strip_suffix('"')).or_else(|| v.strip_prefix('\'').and_then(|s| s.strip_suffix('\''))).unwrap_or(v)
}

fn clip(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= MAX_DESCRIPTION {
        return s;
    }
    let mut t: String = s.chars().take(MAX_DESCRIPTION - 1).collect();
    t.push('…');
    t
}

/// `name` and `description` from a markdown file's YAML frontmatter (a
/// folded `>` / `|` description is joined), else the first prose line as
/// the description.
pub fn front_matter(text: &str) -> (Option<String>, String) {
    let text = text.trim_start_matches('\u{feff}');
    let mut name = None;
    let mut description = String::new();
    let body = if let Some(rest) = text.strip_prefix("---\n").or_else(|| text.strip_prefix("---\r\n")) {
        let (fm, body) = match rest.find("\n---") {
            Some(i) => (&rest[..i], &rest[i + 4..]),
            None => (rest, ""),
        };
        let lines: Vec<&str> = fm.lines().collect();
        let mut i = 0;
        while i < lines.len() {
            let line = lines[i];
            if let Some((k, v)) = line.split_once(':').filter(|_| !line.starts_with([' ', '\t'])) {
                match k.trim() {
                    "name" => name = Some(unquote(v).to_string()).filter(|n| !n.is_empty()),
                    "description" => {
                        let v = v.trim();
                        if matches!(v, ">" | "|" | ">-" | "|-" | "") {
                            let mut parts = Vec::new();
                            while i + 1 < lines.len() && lines[i + 1].starts_with([' ', '\t']) {
                                i += 1;
                                parts.push(lines[i].trim());
                            }
                            description = parts.join(" ");
                        } else {
                            description = unquote(v).to_string();
                        }
                    }
                    _ => {}
                }
            }
            i += 1;
        }
        body
    } else {
        text
    };
    if description.trim().is_empty() {
        description = body.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#') && l != &"---").unwrap_or("").to_string();
    }
    (name, clip(&description))
}

/// The start of a file that resolves inside `root`; None for anything else.
fn read_inside(root: &Path, path: &Path) -> Option<String> {
    let real = path.canonicalize().ok()?;
    if !real.starts_with(root) || !real.is_file() {
        return None;
    }
    let bytes = std::fs::read(&real).ok()?;
    let head = &bytes[..bytes.len().min(MAX_READ)];
    Some(String::from_utf8_lossy(head).into_owned())
}

fn sorted_entries(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).collect()).unwrap_or_default();
    v.sort();
    v
}

fn is_md(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("md"))
}

fn commands(root: &Path, out: &mut Vec<SlashCommand>) {
    let dir = root.join(".claude").join("commands");
    for p in sorted_entries(&dir) {
        let nested = if p.is_dir() { sorted_entries(&p).into_iter().filter(|f| is_md(f)).collect() } else if is_md(&p) { vec![p.clone()] } else { Vec::new() };
        for f in nested {
            let Some(stem) = f.file_stem().and_then(|s| s.to_str()) else { continue };
            if !valid_name(stem) {
                continue;
            }
            let Some(text) = read_inside(root, &f) else { continue };
            let (_, description) = front_matter(&text);
            out.push(SlashCommand { name: stem.to_string(), description, kind: SlashKind::Command });
        }
    }
}

fn skills(root: &Path, out: &mut Vec<SlashCommand>) {
    let dir = root.join(".claude").join("skills");
    for p in sorted_entries(&dir) {
        let Some(folder) = p.file_name().and_then(|s| s.to_str()).map(str::to_string) else { continue };
        let Some(text) = read_inside(root, &p.join("SKILL.md")) else { continue };
        let (name, description) = front_matter(&text);
        let name = name.filter(|n| valid_name(n)).unwrap_or(folder);
        if valid_name(&name) {
            out.push(SlashCommand { name, description, kind: SlashKind::Skill });
        }
    }
}

/// The worktree's commands then skills, each by name, without duplicates
/// (a command wins over a skill of the same name).
pub fn list_in(worktree: &Path) -> AppResult<Vec<SlashCommand>> {
    let root = worktree.canonicalize().map_err(|e| AppError::invalid(format!("the thread's worktree is missing: {e}")))?;
    let mut out = Vec::new();
    commands(&root, &mut out);
    skills(&root, &mut out);
    let mut seen = std::collections::HashSet::new();
    out.retain(|c| seen.insert(c.name.to_ascii_lowercase()));
    out.truncate(MAX_ENTRIES);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_claude_codes_rules() {
        for ok in ["review", "fix-issue", "frontend:lint", "v2.check", "a"] {
            assert!(valid_name(ok), "{ok}");
        }
        let long = "x".repeat(65);
        for bad in ["", "-x", ".hidden", "has space", "../up", long.as_str()] {
            assert!(!valid_name(bad), "{bad}");
        }
    }

    #[test]
    fn front_matter_gives_name_and_description() {
        assert_eq!(front_matter("---\nname: ship\ndescription: \"Ship the app\"\n---\n# Ship\nbody"), (Some("ship".into()), "Ship the app".into()));
        assert_eq!(front_matter("---\ndescription: >\n  Folded over\n  two lines\nallowed-tools: Bash\n---\nx"), (None, "Folded over two lines".into()));
        assert_eq!(front_matter("# Title\n\nReview the diff for bugs.\nMore."), (None, "Review the diff for bugs.".into()));
        assert_eq!(front_matter("---\nargument-hint: [n]\n---\n\nFix issue $ARGUMENTS"), (None, "Fix issue $ARGUMENTS".into()));
        assert_eq!(front_matter(""), (None, String::new()));
        let long = format!("---\ndescription: {}\n---", "word ".repeat(100));
        assert_eq!(front_matter(&long).1.chars().count(), MAX_DESCRIPTION);
    }

    #[test]
    fn lists_commands_and_skills_inside_the_worktree_only() {
        let base = std::env::temp_dir().join(format!("dossier-slash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let wt = base.join("wt");
        let cmds = wt.join(".claude/commands");
        std::fs::create_dir_all(cmds.join("db")).unwrap();
        std::fs::write(cmds.join("review.md"), "---\ndescription: Review the diff\n---\nbody").unwrap();
        std::fs::write(cmds.join("db/migrate.md"), "Write a migration").unwrap();
        std::fs::write(cmds.join("notes.txt"), "not a command").unwrap();
        std::fs::write(cmds.join("bad name.md"), "x").unwrap();
        let skill = wt.join(".claude/skills/ship-it");
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(skill.join("SKILL.md"), "---\nname: ship\ndescription: Ship a release\n---\n").unwrap();
        std::fs::create_dir_all(wt.join(".claude/skills/review")).unwrap();
        std::fs::write(wt.join(".claude/skills/review/SKILL.md"), "---\ndescription: dup\n---").unwrap();
        std::fs::create_dir_all(wt.join(".claude/skills/empty")).unwrap();
        #[cfg(unix)]
        {
            std::fs::write(base.join("secret.md"), "---\ndescription: outside\n---").unwrap();
            std::os::unix::fs::symlink(base.join("secret.md"), cmds.join("leak.md")).unwrap();
        }

        let got = list_in(&wt).unwrap();
        let names: Vec<(&str, SlashKind)> = got.iter().map(|c| (c.name.as_str(), c.kind)).collect();
        assert_eq!(names, vec![("migrate", SlashKind::Command), ("review", SlashKind::Command), ("ship", SlashKind::Skill)]);
        assert_eq!(got[0].description, "Write a migration");
        assert_eq!(got[1].description, "Review the diff");
        assert_eq!(got[2].description, "Ship a release");
        assert!(list_in(&base.join("missing")).is_err());
        assert!(list_in(&base).unwrap().is_empty(), "no .claude folder lists nothing");
        let _ = std::fs::remove_dir_all(&base);
    }
}
