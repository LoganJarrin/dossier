//! The whole program as plain text, and back. One day per `##` heading, one
//! exercise per line:
//!
//! ```text
//! ## Mon: Chest + Back A — Push / Pull
//! Plate-loaded incline press 4x6-10 (chest)
//! Pull-ups / pulldown 4x6-12 [bw+] (back) | variants: Pull-ups, Neutral-grip pulldown
//! Cable lateral raise 4x12-20 (side delts) — Controlled 2–3s eccentric.
//! ```
//!
//! Heading: `## [Weekday:] Title [— tag]`. Exercise: `Name [sets×reps]
//! [[mode]] [(muscle)] [| variants: a, b] [— note]`. The sets×reps token
//! anchors the line, so a name may hold brackets or slashes; the note is
//! always last. `parse` is forgiving (×, x or *, "8" or "6-8", extra spaces,
//! bullets) and reports every bad line at once.

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

use crate::modules::workouts::calc::program::muscle_of;
use crate::modules::workouts::model::{Exercise, LoadMode, WorkoutDay};
use crate::modules::workouts::names::MUSCLES;

pub const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const WEEKDAY_NAMES: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

pub const MAX_DAYS: usize = 7;
pub const MAX_TEXT: usize = 200_000;

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LineError {
    /// 1-based
    pub line: u32,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scheme {
    pub sets: i64,
    pub rep_low: i64,
    pub rep_high: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedExercise {
    pub line: u32,
    pub name: String,
    /// None: keep a matched exercise's sets and reps (a new one gets 3×8–12)
    pub scheme: Option<Scheme>,
    /// No tag means weighted.
    pub mode: LoadMode,
    /// None: keep a matched exercise's muscle
    pub muscle: Option<String>,
    pub note: Option<String>,
    pub variants: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedDay {
    pub line: u32,
    /// None: keep a matched day's weekday, else take a free one
    pub dow: Option<u32>,
    pub title: String,
    pub tag: String,
    pub exercises: Vec<ParsedExercise>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParsedProgram {
    pub days: Vec<ParsedDay>,
}

pub fn weekday_name(dow: u32) -> &'static str {
    WEEKDAY_NAMES.get(dow as usize).copied().unwrap_or("Sunday")
}

/// "3x8" or "4x6-10"; plain ASCII so it is easy to type back.
pub fn scheme_text(sets: i64, lo: i64, hi: i64) -> String {
    if lo == hi {
        format!("{sets}x{hi}")
    } else {
        format!("{sets}x{lo}-{hi}")
    }
}

fn heading(d: &WorkoutDay) -> String {
    let wd = WEEKDAYS.get(d.dow as usize).copied().unwrap_or("Sun");
    let mut s = format!("## {wd}: {}", d.title.trim());
    if !d.tag.trim().is_empty() {
        s.push_str(" — ");
        s.push_str(d.tag.trim());
    } else if note_sep(&d.title).is_some() {
        // an empty tag, so a dash in the title isn't read as the tag
        s.push_str(" —");
    }
    s
}

pub fn exercise_line(e: &Exercise) -> String {
    let mut s = format!("{} {}", e.name.trim(), scheme_text(e.sets, e.rep_low, e.rep_high));
    match e.mode {
        LoadMode::Weighted => {}
        LoadMode::Bw => s.push_str(" [bw]"),
        LoadMode::BwPlus => s.push_str(" [bw+]"),
    }
    // a muscle the parser wouldn't accept (from an old import) is left out
    if let Ok(m) = parse_muscle(&muscle_of(e)) {
        s.push_str(&format!(" ({m})"));
    }
    if !e.variants.is_empty() {
        s.push_str(" | variants: ");
        s.push_str(&e.variants.join(", "));
    }
    if let Some(n) = e.note.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        s.push_str(" — ");
        s.push_str(n);
    }
    s
}

/// The program as text; `parse(to_text(p))` gives the same program back.
pub fn to_text(p: &[WorkoutDay]) -> String {
    let mut out = String::new();
    for (i, d) in p.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&heading(d));
        out.push('\n');
        for e in &d.exercises {
            out.push_str(&exercise_line(e));
            out.push('\n');
        }
    }
    out
}

static SCHEME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|\s)([0-9]{1,3})\s*[x×*]\s*([0-9]{1,3})(?:\s*(?:-|–|to)\s*([0-9]{1,3}))?").expect("scheme regex")
});

/// Where the first note separator starts and ends: an em dash anywhere, else
/// a spaced `--`, en dash or hyphen.
fn note_sep(s: &str) -> Option<(usize, usize)> {
    if let Some(i) = s.find('—') {
        return Some((i, i + '—'.len_utf8()));
    }
    [" -- ", " – ", " - "].iter().filter_map(|sep| s.find(sep).map(|i| (i, i + sep.len()))).min()
}

fn split_note(s: &str) -> Option<(&str, &str)> {
    note_sep(s).map(|(a, b)| (&s[..a], &s[b..]))
}

/// A leading separator (the head already ended, so no spaces are needed).
fn strip_lead_sep(s: &str) -> Option<&str> {
    ["—", "--", "–", "-"].iter().find_map(|p| s.strip_prefix(p))
}

fn weekday(word: &str) -> Option<u32> {
    let w = word.to_lowercase();
    if w.len() < 3 {
        return None;
    }
    if w == "weds" {
        return Some(3);
    }
    WEEKDAY_NAMES.iter().position(|n| n.to_lowercase().starts_with(&w)).map(|i| i as u32)
}

fn split_weekday(s: &str) -> (Option<u32>, &str) {
    let end = s.find(|c: char| !c.is_alphabetic()).unwrap_or(s.len());
    let Some(d) = weekday(&s[..end]) else { return (None, s) };
    let after = s[end..].trim_start();
    if after.is_empty() {
        return (Some(d), "");
    }
    for sep in [":", "·", ".", ",", "|"] {
        if let Some(r) = after.strip_prefix(sep) {
            return (Some(d), r.trim_start());
        }
    }
    (None, s)
}

fn parse_heading(line: u32, s: &str) -> Result<ParsedDay, String> {
    let body = s.trim_start_matches('#').trim();
    let (dow, rest) = split_weekday(body);
    let (title, tag) = match split_note(rest) {
        Some((a, b)) => (a.trim(), b.trim()),
        None => (rest.trim(), ""),
    };
    let title = match (title.is_empty(), dow) {
        (false, _) => title.to_string(),
        (true, Some(d)) => weekday_name(d).to_string(),
        (true, None) => return Err("Give the day a title after ##, like “## Mon: Push”".into()),
    };
    if title.chars().count() > 80 {
        return Err("A day title is limited to 80 characters".into());
    }
    if tag.chars().count() > 80 {
        return Err("A day tag is limited to 80 characters".into());
    }
    Ok(ParsedDay { line, dow, title, tag: tag.to_string(), exercises: vec![] })
}

fn parse_mode(t: &str) -> Result<LoadMode, String> {
    let k: String = t.to_lowercase().chars().filter(|c| !c.is_whitespace() && !matches!(c, '_' | '-')).collect();
    match k.as_str() {
        "" | "load" | "loaded" | "weighted" | "weight" | "kg" | "lb" | "lbs" => Ok(LoadMode::Weighted),
        "bw" | "bodyweight" => Ok(LoadMode::Bw),
        "bw+" | "bwplus" | "bw+load" | "bw+weight" | "bw+kg" | "bodyweight+" | "bodyweight+weight" | "bodyweight+load" => {
            Ok(LoadMode::BwPlus)
        }
        _ => Err(format!("Unknown loading “[{}]”: use [load], [bw] or [bw+]", t.trim())),
    }
}

fn parse_muscle(t: &str) -> Result<String, String> {
    let k = t.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    MUSCLES
        .iter()
        .find(|m| **m == k)
        .map(|m| m.to_string())
        .ok_or_else(|| format!("Unknown muscle “{}”: use one of {}", t.trim(), MUSCLES.join(", ")))
}

struct Head<'a> {
    name: &'a str,
    scheme: Option<Scheme>,
    mode: Option<LoadMode>,
    muscle: Option<String>,
    tail: &'a str,
}

/// `[mode]` and `(muscle)` tokens after the sets×reps, in any order, then
/// what is left: nothing, `| variants…` or `— note`.
fn tokens(after: &str) -> Result<(Option<LoadMode>, Option<String>, &str), String> {
    let mut rest = after.trim_start();
    for word in ["reps", "rep"] {
        let lower = rest.get(..word.len()).map(str::to_lowercase);
        if lower.as_deref() == Some(word) && rest[word.len()..].chars().next().is_none_or(|c| !c.is_alphanumeric()) {
            rest = rest[word.len()..].trim_start();
            break;
        }
    }
    let (mut mode, mut muscle) = (None, None);
    loop {
        if let Some(r) = rest.strip_prefix('[') {
            let close = r.find(']').ok_or("Close the [ with ]")?;
            mode = Some(parse_mode(&r[..close])?);
            rest = r[close + 1..].trim_start();
        } else if let Some(r) = rest.strip_prefix('(') {
            let close = r.find(')').ok_or("Close the ( with )")?;
            muscle = Some(parse_muscle(&r[..close])?);
            rest = r[close + 1..].trim_start();
        } else {
            break;
        }
    }
    if rest.is_empty() || rest.starts_with('|') || strip_lead_sep(rest).is_some() {
        Ok((mode, muscle, rest))
    } else {
        Err(format!("Didn't understand “{rest}” after the sets and reps; start a note with —"))
    }
}

fn scheme_of(sets: &str, a: &str, b: Option<&str>) -> Result<Scheme, String> {
    let n = |s: &str| s.parse::<i64>().map_err(|_| format!("“{s}” is not a number"));
    let sets = n(sets)?;
    let (mut lo, mut hi) = (n(a)?, b.map(n).transpose()?.unwrap_or(n(a)?));
    if lo > hi {
        std::mem::swap(&mut lo, &mut hi);
    }
    if !(1..=20).contains(&sets) {
        return Err("Sets must be between 1 and 20".into());
    }
    if hi > 100 {
        return Err("Reps must be between 0 and 100".into());
    }
    Ok(Scheme { sets, rep_low: lo, rep_high: hi })
}

/// The line split at its sets×reps token: the first candidate with a name
/// before it and only tokens, variants or a note after it.
fn with_scheme(s: &str) -> Result<Option<Head<'_>>, String> {
    let mut first_err = None;
    for c in SCHEME.captures_iter(s) {
        let (Some(whole), Some(sets), Some(a)) = (c.get(0), c.get(1), c.get(2)) else { continue };
        let next = s[whole.end()..].chars().next();
        if next.is_some_and(|ch| !(ch.is_whitespace() || matches!(ch, '[' | '(' | '|' | '—'))) {
            continue;
        }
        let name = s[..sets.start()].trim();
        if name.is_empty() {
            continue;
        }
        let parsed = scheme_of(sets.as_str(), a.as_str(), c.get(3).map(|m| m.as_str()))
            .and_then(|sc| tokens(&s[whole.end()..]).map(|(mode, muscle, tail)| (sc, mode, muscle, tail)));
        match parsed {
            Ok((sc, mode, muscle, tail)) => return Ok(Some(Head { name, scheme: Some(sc), mode, muscle, tail })),
            Err(e) => {
                first_err.get_or_insert(e);
            }
        }
    }
    first_err.map_or(Ok(None), Err)
}

/// A line with no sets×reps: the name runs to the first `|` or note
/// separator, less trailing `[mode]` and `(known muscle)` tokens.
fn without_scheme(s: &str) -> Result<Head<'_>, String> {
    let cut = [s.find('|'), note_sep(s).map(|(a, _)| a)].into_iter().flatten().min().unwrap_or(s.len());
    let (mut head, tail) = s.split_at(cut);
    let (mut mode, mut muscle) = (None, None);
    loop {
        let h = head.trim_end();
        if let (Some(inner), Some(open)) = (h.strip_suffix(']'), h.rfind('[')) {
            mode = Some(parse_mode(&inner[open + 1..])?);
            head = &h[..open];
            continue;
        }
        if let (Some(inner), Some(open)) = (h.strip_suffix(')'), h.rfind('(')) {
            if let Ok(m) = parse_muscle(&inner[open + 1..]) {
                muscle = Some(m);
                head = &h[..open];
                continue;
            }
        }
        break;
    }
    Ok(Head { name: head.trim(), scheme: None, mode, muscle, tail })
}

fn parse_variants(v: &str) -> Result<Vec<String>, String> {
    let v = v.trim();
    let lower = v.to_ascii_lowercase();
    let v = ["variants:", "variant:", "alternatives:", "alts:", "alt:", "or:"]
        .iter()
        .find(|p| lower.starts_with(*p))
        .map_or(v, |p| &v[p.len()..]);
    let out: Vec<String> = v.split([',', ';']).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
    if out.len() > 10 || out.iter().any(|x| x.chars().count() > 80) {
        return Err("Up to 10 alternatives of 80 characters each".into());
    }
    Ok(out)
}

fn clean_note(n: &str) -> Result<Option<String>, String> {
    let n = n.trim();
    if n.chars().count() > 300 {
        return Err("A note is limited to 300 characters".into());
    }
    Ok(Some(n.to_string()).filter(|n| !n.is_empty()))
}

/// `| variants… [— note]`, or `— note [| variants: …]`.
fn parse_tail(t: &str) -> Result<(Vec<String>, Option<String>), String> {
    let t = t.trim();
    if let Some(r) = t.strip_prefix('|') {
        return match split_note(r) {
            Some((v, n)) => Ok((parse_variants(v)?, clean_note(n)?)),
            None => Ok((parse_variants(r)?, None)),
        };
    }
    let Some(note) = strip_lead_sep(t) else { return Ok((vec![], None)) };
    let lower = note.to_ascii_lowercase();
    match ["| variants:", "|variants:"].iter().find_map(|p| lower.find(p)) {
        Some(i) => Ok((parse_variants(&note[i + 1..])?, clean_note(&note[..i])?)),
        None => Ok((vec![], clean_note(note)?)),
    }
}

fn strip_bullet(s: &str) -> &str {
    for b in ["- ", "* ", "• "] {
        if let Some(r) = s.strip_prefix(b) {
            return r.trim_start();
        }
    }
    let digits = s.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && digits < 3 {
        if let Some(r) = s[digits..].strip_prefix(". ").or_else(|| s[digits..].strip_prefix(") ")) {
            return r.trim_start();
        }
    }
    s
}

fn parse_exercise(line: u32, raw: &str) -> Result<ParsedExercise, String> {
    let s = strip_bullet(raw);
    let head = match with_scheme(s)? {
        Some(h) => h,
        None => without_scheme(s)?,
    };
    if head.name.is_empty() {
        return Err("Name the exercise before its sets and reps".into());
    }
    if head.name.chars().count() > 120 {
        return Err("An exercise name is limited to 120 characters".into());
    }
    let (variants, note) = parse_tail(head.tail)?;
    Ok(ParsedExercise {
        line,
        name: head.name.to_string(),
        scheme: head.scheme,
        mode: head.mode.unwrap_or(LoadMode::Weighted),
        muscle: head.muscle,
        note,
        variants,
    })
}

fn err(line: u32, message: impl Into<String>) -> LineError {
    LineError { line, message: message.into() }
}

fn check_days(days: &[ParsedDay], errors: &mut Vec<LineError>) {
    if let Some(d) = days.get(MAX_DAYS) {
        errors.push(err(d.line, "A week has seven days; remove a day or merge two"));
    }
    let mut seen: [Option<u32>; 7] = [None; 7];
    for d in days {
        let Some(w) = d.dow else { continue };
        match seen[w as usize] {
            Some(first) => errors.push(err(d.line, format!("{} is already used by the day on line {first}", weekday_name(w)))),
            None => seen[w as usize] = Some(d.line),
        }
    }
}

/// Parse the whole text. Every bad line is reported, sorted by line.
pub fn parse(text: &str) -> Result<ParsedProgram, Vec<LineError>> {
    let mut days: Vec<ParsedDay> = vec![];
    let mut errors = vec![];
    for (i, raw) in text.lines().enumerate() {
        let line = i as u32 + 1;
        let s = raw.trim();
        if s.is_empty() || s.starts_with("//") || (s.starts_with('#') && !s.starts_with("##")) {
            continue;
        }
        if s.starts_with("##") {
            match parse_heading(line, s) {
                Ok(d) => days.push(d),
                Err(m) => {
                    errors.push(err(line, m));
                    days.push(ParsedDay { line, dow: None, title: String::new(), tag: String::new(), exercises: vec![] });
                }
            }
            continue;
        }
        let Some(day) = days.last_mut() else {
            errors.push(err(line, "Start with a day heading, like “## Mon: Push”, above the first exercise"));
            continue;
        };
        match parse_exercise(line, s) {
            Ok(e) => day.exercises.push(e),
            Err(m) => errors.push(err(line, m)),
        }
    }
    if days.is_empty() && errors.is_empty() {
        errors.push(err(1, "Add at least one day: a line starting with ## and the day's title"));
    }
    check_days(&days, &mut errors);
    if errors.is_empty() {
        Ok(ParsedProgram { days })
    } else {
        errors.sort_by_key(|e| e.line);
        Err(errors)
    }
}

#[cfg(test)]
#[path = "text_tests.rs"]
mod tests;
