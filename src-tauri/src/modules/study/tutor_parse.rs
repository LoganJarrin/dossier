//! Pure parser for the summary block a Claude tutor session ends with:
//!
//! ```text
//! SAT: math 12 / rw 0
//! MISSES: Algebra | careless | dropped a sign      (or "none"; one per line)
//! CALC: Unit 1 2 Albert sets done
//! PHYSICS: sheet done no; missed topics: a, b, c
//! NEXT: …; retry 16 Oct: …
//! ```
//!
//! The course labels (`CALC`, `PHYSICS` above) are each course's
//! `tutor_section` in the personal config: the course with `albert = true`
//! reads units and sets, the one with `weekly_sheet = true` the sheet.
//!
//! Lines may be missing, reordered, lower-case or wrapped in markdown and code
//! fences. Nothing here fails: what cannot be read becomes a warning.

use std::sync::LazyLock;

use chrono::NaiveDate;
use regex::Regex;
use serde::Serialize;

use super::tutor_retry::{self, Retry};
use super::vocab::{self, CAUSES, SAT, STUDY};
use crate::core::personal::Course;

/// Per-section cap on SAT questions from one session (matches one `SatOp::Bump`).
pub const MAX_SAT_PER_SESSION: u32 = 1000;
const MAX_NOTE_CHARS: usize = 280;
const MAX_TOPIC_CHARS: usize = 120;

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Miss {
    pub domain: String,
    pub cause: String,
    pub note: String,
}

/// The Albert course's section (named for the course it was written for).
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Precalc {
    pub unit: Option<u8>,
    pub albert_sets: Option<u32>,
    pub text: String,
}

/// The weekly-sheet course's section.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Physics {
    pub sheet_done: Option<bool>,
    pub missed_topics: Vec<String>,
    pub text: String,
}

/// One line of the block as written (markdown removed), for the journal.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub label: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TutorLog {
    pub sat_math: u32,
    pub sat_rw: u32,
    pub misses: Vec<Miss>,
    pub precalc: Option<Precalc>,
    pub physics: Option<Physics>,
    pub next: String,
    pub retries: Vec<Retry>,
    pub lines: Vec<Line>,
    /// Best guess at what the session was about (a `[study.tutor]` subject).
    pub subject: String,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Sat,
    Misses,
    Precalc,
    Physics,
    Next,
    Other,
    Loose,
}

static MATH_FIRST: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bmath\b\s*[:=]?\s*(\d+)").expect("sat math regex"));
static MATH_AFTER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(\d+)\s*(?:q(?:uestions)?\s+)?math\b").expect("sat math regex"));
static RW_FIRST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:rw|r&w|r/w|reading(?:\s*(?:and|&)\s*writing)?|verbal)\b\s*[:=]?\s*(\d+)").expect("sat rw regex")
});
static RW_AFTER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(\d+)\s*(?:q(?:uestions)?\s+)?(?:rw|r&w|r/w|reading|verbal)\b").expect("sat rw regex")
});
static UNIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bunit\s*(\d{1,2})\b").expect("unit regex"));
static SETS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(\d{1,3}|no|zero|one|two|three|four|five|six|seven|eight|nine|ten)\s+(?:albert(?:\.io)?\s+)?sets?\b|\balbert(?:\.io)?(?:\s+sets?)?\s*[:=]\s*(\d{1,3})\b")
        .expect("sets regex")
});
static SHEET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\bsheet\b(\s+done)?\s*[:=,\-]?\s*(?:(yes|no|y|n|true|false|not\s+done|done)\b)?").expect("sheet regex")
});
static TOPICS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bmiss(?:ed|es)?\s+topics?\s*[:\-–]\s*(.+)$").expect("topics regex"));

/// A course section's labels: its `tutor_section` and aliases.
fn section_labels(c: &Course) -> impl Iterator<Item = &String> {
    c.tutor_section.iter().chain(&c.tutor_aliases)
}

fn names_section(c: &Course, label_key_: &str) -> bool {
    section_labels(c).any(|l| label_key(l) == label_key_)
}

/// The tutor-section labels of the Albert and weekly-sheet courses, in course order.
fn course_sections() -> Vec<&'static str> {
    vocab::courses()
        .iter()
        .filter(|c| c.albert || c.weekly_sheet)
        .filter_map(|c| c.tutor_section.as_deref())
        .collect()
}

/// Known section labels, by their lowercase letters and digits.
fn known_kind(label_key: &str) -> Option<Kind> {
    Some(match label_key {
        "sat" | "satpractice" => Kind::Sat,
        "misses" | "miss" | "missed" | "satmisses" | "errors" | "mistakes" => Kind::Misses,
        "next" | "nexttime" | "nextsession" | "todo" => Kind::Next,
        k if vocab::albert_course().is_some_and(|c| names_section(c, k)) => Kind::Precalc,
        k if vocab::sheet_course().is_some_and(|c| names_section(c, k)) => Kind::Physics,
        _ => return None,
    })
}

/// The subject name of the Albert (`Kind::Precalc`) or sheet course's section.
fn section_subject(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Precalc => vocab::albert_course().map(Course::short),
        Kind::Physics => vocab::sheet_course().map(Course::short),
        _ => None,
    }
}

fn label_key(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// `LABEL: text` when the part before the first colon is a section label: a
/// known one in any case, or an all-caps word or two ("HISTORY", "ENGLISH 10").
fn split_label(line: &str) -> Option<(Kind, String, String)> {
    let (label, rest) = line.split_once(':')?;
    let label = label.trim();
    let shaped = (2..=24).contains(&label.chars().count())
        && label.chars().next().is_some_and(char::is_alphabetic)
        && label.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '&' | '-' | '/'));
    if !shaped {
        return None;
    }
    let kind = match known_kind(&label_key(label)) {
        Some(k) => k,
        None if label.chars().filter(|c| c.is_alphabetic()).all(char::is_uppercase) => Kind::Other,
        None if vocab::subject_for_label(label).is_some() => Kind::Other,
        None => return None,
    };
    Some((kind, label.to_string(), rest.trim().to_string()))
}

/// Drop list, quote and heading markers, bold and code marks.
fn clean_line(line: &str) -> String {
    let mut s = line.trim().replace("**", "").replace("__", "").replace('`', "");
    loop {
        let t = s.trim_start();
        let stripped = ["> ", "- ", "* ", "+ ", "• ", "– "]
            .iter()
            .find_map(|m| t.strip_prefix(*m))
            .or_else(|| t.strip_prefix('#').map(|r| r.trim_start_matches('#')))
            .or_else(|| {
                let digits = t.chars().take_while(char::is_ascii_digit).count();
                let rest = &t[digits..];
                (digits > 0 && digits <= 2)
                    .then(|| rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")))
                    .flatten()
            });
        match stripped {
            Some(r) => s = r.to_string(),
            None => return t.trim().to_string(),
        }
    }
}

/// Put inline section labels ("… MISSES: none CALC: …") on their own lines.
fn split_inline_labels(raw: &str) -> String {
    let labels = ["SAT", "MISSES"].into_iter().chain(course_sections()).chain(["NEXT"]);
    let mut out = raw.to_string();
    for label in labels {
        out = out.replace(&format!(" {label}:"), &format!("\n{label}:"));
    }
    out
}

fn is_none(text: &str) -> bool {
    let t = text.trim().trim_end_matches('.').to_lowercase();
    ["", "none", "no", "0", "-", "—", "n/a", "na", "nil", "nothing", "none today", "zero"].contains(&t.as_str())
}

fn word_number(w: &str) -> Option<u32> {
    let words = ["no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
    match w.to_lowercase().as_str() {
        "zero" => Some(0),
        l => words.iter().position(|x| *x == l).map(|i| i as u32).or_else(|| l.parse().ok()),
    }
}

fn captured_number(re: &Regex, text: &str) -> Option<u32> {
    let c = re.captures(text)?;
    c.get(1).or_else(|| c.get(2)).and_then(|m| m.as_str().parse().ok())
}

fn parse_sat(text: &str, warnings: &mut Vec<String>) -> (u32, u32) {
    let math = captured_number(&MATH_FIRST, text).or_else(|| captured_number(&MATH_AFTER, text));
    let rw = captured_number(&RW_FIRST, text).or_else(|| captured_number(&RW_AFTER, text));
    if math.is_none() && rw.is_none() && !is_none(text) {
        warnings.push(format!("Could not read SAT counts from “{text}”; write it as math 12 / rw 8."));
    }
    let cap = |n: Option<u32>, what: &str, warnings: &mut Vec<String>| {
        let n = n.unwrap_or(0);
        if n > MAX_SAT_PER_SESSION {
            warnings.push(format!("{n} SAT {what} questions is more than one session can add, so it was capped at {MAX_SAT_PER_SESSION}."));
        }
        n.min(MAX_SAT_PER_SESSION)
    };
    (cap(math, "math", warnings), cap(rw, "reading and writing", warnings))
}

fn parse_miss(text: &str, warnings: &mut Vec<String>) -> Option<Miss> {
    if is_none(text) {
        return None;
    }
    if text.trim().chars().all(|c| c.is_ascii_digit()) {
        warnings.push(format!("MISSES says {} but gives no domain | cause lines, so none were logged.", text.trim()));
        return None;
    }
    let parts: Vec<&str> = if text.contains('|') { text.split('|').collect() } else { text.splitn(3, ',').collect() };
    if parts.len() < 2 {
        warnings.push(format!("Skipped the miss “{text}”: write misses as domain | cause | note."));
        return None;
    }
    let (a, b) = (parts[0].trim(), parts[1].trim());
    let resolved = match (vocab::domain(a), vocab::cause(b)) {
        (Some(d), Some(c)) => Some((d, c)),
        _ => vocab::domain(b).zip(vocab::cause(a)),
    };
    let Some((domain, cause)) = resolved else {
        let why = if vocab::domain(a).is_none() {
            format!("“{a}” is not a domain I know")
        } else {
            format!("“{b}” is not a cause I know ({})", CAUSES.join(", "))
        };
        warnings.push(format!("Skipped the miss “{}”: {why}.", text.trim()));
        return None;
    };
    let note = parts[2..].join("|").trim().chars().take(MAX_NOTE_CHARS).collect();
    Some(Miss { domain: domain.into(), cause: cause.into(), note })
}

fn parse_precalc(text: &str, warnings: &mut Vec<String>) -> Precalc {
    let unit = captured_number(&UNIT, text).and_then(|u| u8::try_from(u).ok()).filter(|u| *u > 0);
    let albert_sets = SETS.captures(text).and_then(|c| c.get(1).or_else(|| c.get(2))).and_then(|m| word_number(m.as_str()));
    if albert_sets.is_some_and(|n| n > 0) && unit.is_none() {
        let label = vocab::albert_course().and_then(|c| c.tutor_section.as_deref()).unwrap_or("The practice line");
        warnings.push(format!("{label} mentions Albert sets but no unit, so no unit was marked."));
    }
    Precalc { unit, albert_sets, text: text.to_string() }
}

/// Split on any of `seps` outside parentheses and brackets; parts come back
/// trimmed, empty ones dropped.
pub fn split_top_level(s: &str, seps: &[char]) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut depth = 0i32;
    for c in s.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            _ => {}
        }
        if seps.contains(&c) && depth == 0 {
            out.push(String::new());
        } else if let Some(last) = out.last_mut() {
            last.push(c);
        }
    }
    out.into_iter().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect()
}

fn parse_physics(text: &str) -> Physics {
    let sheet_done = SHEET.captures(text).and_then(|c| match c.get(2).map(|m| m.as_str().to_lowercase()) {
        Some(v) if ["yes", "y", "true", "done"].contains(&v.as_str()) => Some(true),
        Some(_) => Some(false),
        None => c.get(1).map(|_| true),
    });
    let mut missed_topics: Vec<String> = Vec::new();
    for clause in tutor_retry::clauses(text) {
        let Some(list) = TOPICS.captures(&clause).and_then(|c| c.get(1)) else { continue };
        for topic in split_top_level(list.as_str(), &[',']) {
            let t: String = topic.trim_end_matches('.').trim().chars().take(MAX_TOPIC_CHARS).collect();
            if !t.is_empty() && !missed_topics.iter().any(|x| x.to_lowercase() == t.to_lowercase()) {
                missed_topics.push(t);
            }
        }
    }
    Physics { sheet_done, missed_topics, text: text.to_string() }
}

/// Group cleaned lines into labelled sections. MISSES keeps one entry per
/// line; other sections absorb unlabelled continuation lines.
fn sections(raw: &str) -> Vec<(Kind, Line)> {
    let mut out: Vec<(Kind, Line)> = Vec::new();
    for line in split_inline_labels(raw).lines() {
        if line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~") {
            continue;
        }
        let line = clean_line(line);
        if line.is_empty() {
            continue;
        }
        if let Some((kind, label, text)) = split_label(&line) {
            out.push((kind, Line { label, text }));
            continue;
        }
        let last = out.last().map(|(k, l)| (*k, l.label.clone(), l.text.clone()));
        match last {
            Some((Kind::Misses, label, _)) => out.push((Kind::Misses, Line { label, text: line })),
            Some((kind, label, prev)) => {
                let text = if prev.is_empty() { line } else { format!("{prev} {line}") };
                out.pop();
                out.push((kind, Line { label, text }));
            }
            None => out.push((Kind::Loose, Line { label: String::new(), text: line })),
        }
    }
    out
}

fn session_subject(secs: &[(Kind, Line)], sat_activity: bool) -> String {
    let text: String = secs
        .iter()
        .filter(|(k, l)| !matches!(k, Kind::Sat | Kind::Misses) && !l.text.to_lowercase().starts_with("see "))
        .map(|(k, l)| {
            let tag = match k {
                Kind::Precalc | Kind::Physics => section_subject(*k).map(str::to_lowercase).unwrap_or_default(),
                Kind::Other => l.label.clone(),
                _ => String::new(),
            };
            format!("{tag} {}\n", l.text)
        })
        .collect();
    match vocab::guess_subject(&text) {
        Some(s) => s.to_string(),
        None if sat_activity => SAT.to_string(),
        None => STUDY.to_string(),
    }
}

pub fn parse(raw: &str, session: NaiveDate) -> TutorLog {
    let secs = sections(raw);
    let mut warnings = Vec::new();
    let (mut sat_math, mut sat_rw) = (0, 0);
    let mut misses = Vec::new();
    let (mut precalc, mut physics) = (None, None);
    let mut next: Vec<String> = Vec::new();
    for (kind, line) in &secs {
        match kind {
            Kind::Sat => {
                let (m, r) = parse_sat(&line.text, &mut warnings);
                sat_math = (sat_math + m).min(MAX_SAT_PER_SESSION);
                sat_rw = (sat_rw + r).min(MAX_SAT_PER_SESSION);
            }
            Kind::Misses => misses.extend(parse_miss(&line.text, &mut warnings)),
            Kind::Precalc => precalc = Some(parse_precalc(&line.text, &mut warnings)),
            Kind::Physics => physics = Some(parse_physics(&line.text)),
            Kind::Next => next.push(line.text.clone()),
            Kind::Other | Kind::Loose => {}
        }
    }
    if !secs.iter().any(|(k, _)| !matches!(k, Kind::Other | Kind::Loose)) {
        let mut labels = vec!["SAT", "MISSES"];
        labels.extend(course_sections());
        warnings.push(format!("None of the {} or NEXT lines were found, so only the journal gets this text.", labels.join(", ")));
    }
    let subject = session_subject(&secs, sat_math + sat_rw > 0 || !misses.is_empty());
    let mut retries: Vec<Retry> = Vec::new();
    for (kind, line) in &secs {
        let label_subject = match kind {
            Kind::Sat | Kind::Misses => continue,
            Kind::Precalc | Kind::Physics => section_subject(*kind),
            Kind::Other => vocab::subject_for_label(&line.label),
            Kind::Next | Kind::Loose => None,
        };
        let (found, w) = tutor_retry::find(&line.text, session, label_subject, &subject);
        warnings.extend(w);
        for r in found {
            if !retries.iter().any(|x| x.day == r.day && x.text.to_lowercase() == r.text.to_lowercase()) {
                retries.push(r);
            }
        }
    }
    TutorLog {
        sat_math,
        sat_rw,
        misses,
        precalc,
        physics,
        next: next.join(" "),
        retries,
        lines: secs.into_iter().map(|(_, l)| l).collect(),
        subject,
        warnings,
    }
}

#[cfg(test)]
#[path = "tutor_parse_tests.rs"]
pub(crate) mod tests;
