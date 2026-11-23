//! The shape of one ⌘K search result and the text helpers every module's
//! `search` uses: LIKE patterns, title ranking and highlighted snippets.
//! Home aggregates; each module searches its own tables.
//! Highlights are U+0002 … U+0003 control characters, never HTML.

use serde::Serialize;

use crate::core::error::AppResult;

pub const HL_START: char = '\u{2}';
pub const HL_END: char = '\u{3}';
/// Characters of context on each side of a highlighted match.
const SNIPPET_RADIUS: usize = 40;
/// Longest text scanned for a snippet.
const SNIPPET_SCAN: usize = 4000;
const TITLE_CHARS: usize = 90;

/// Rank values, best first.
pub const RANK_EXACT: u8 = 0;
pub const RANK_PREFIX: u8 = 1;
pub const RANK_CONTAINS: u8 = 2;
pub const RANK_BODY: u8 = 3;

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SearchItem {
    /// Group key (Home's `GROUPS`).
    #[serde(skip)]
    pub group: &'static str,
    /// What the item is: note, thread, comment, event, mail, news, exercise,
    /// course, assessment, sat_error.
    pub kind: &'static str,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    /// Context with the match wrapped in U+0002 … U+0003; may be empty.
    pub snippet: String,
    /// A day (YYYY-MM-DD) or an RFC 3339 instant.
    pub date: Option<String>,
    /// In-app route to open.
    pub route: String,
    /// External link for "open in background" (the article, the event). Mail
    /// results open in Dossier's reader instead; their Gmail link only feeds
    /// the reader's labelled "Open in Gmail" button.
    pub href: Option<String>,
    pub rank: u8,
}

impl SearchItem {
    /// An item ranked by how `title` matches `query`; the rest filled in by the caller.
    pub fn new(group: &'static str, kind: &'static str, id: String, title: String, query: &str) -> Self {
        let rank = rank_title(&title, query);
        SearchItem {
            group,
            kind,
            id,
            title,
            subtitle: String::new(),
            snippet: String::new(),
            date: None,
            route: String::new(),
            href: None,
            rank,
        }
    }
}

/// The bound values every source query uses. All user text goes through
/// parameters; LIKE wildcards in it are escaped with `\`. Queries bind
/// `?1` exact, `?2` prefix, `?3` contains (see [`rank_sql`]).
#[derive(Debug, Clone)]
pub struct Pattern {
    /// The trimmed query, for exact comparison, ranking and snippets.
    pub exact: String,
    /// `<escaped>%`
    pub prefix: String,
    /// `%<escaped>%`
    pub contains: String,
}

impl Pattern {
    pub fn new(query: &str) -> Self {
        let q = query.trim();
        let esc = like_escape(q);
        Self { exact: q.to_string(), prefix: format!("{esc}%"), contains: format!("%{esc}%") }
    }
}

/// Escape `\`, `%` and `_` for `LIKE … ESCAPE '\'`.
pub fn like_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for ch in s.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// `CASE` ranking a column against `?1`/`?2`/`?3`, the same rank the frontend
/// shows, so a capped query keeps the best rows. `col` is always a constant
/// column name, never user text.
pub fn rank_sql(col: &str) -> String {
    format!(
        "CASE WHEN lower({col}) = lower(?1) THEN 0 WHEN {col} LIKE ?2 ESCAPE '\\' THEN 1 \
         WHEN {col} LIKE ?3 ESCAPE '\\' THEN 2 ELSE 3 END"
    )
}

fn lower(s: &str) -> String {
    s.to_lowercase()
}

/// Exact title > prefix > contains > body-only.
pub fn rank_title(title: &str, query: &str) -> u8 {
    let (t, q) = (lower(title.trim()), lower(query.trim()));
    if q.is_empty() {
        RANK_BODY
    } else if t == q {
        RANK_EXACT
    } else if t.starts_with(&q) {
        RANK_PREFIX
    } else if t.contains(&q) {
        RANK_CONTAINS
    } else {
        RANK_BODY
    }
}

/// Collapse whitespace and drop control characters (so stored text can never
/// fake a highlight marker).
pub fn clean_text(s: &str) -> String {
    s.split_whitespace()
        .map(|w| w.chars().filter(|c| !c.is_control()).collect::<String>())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A title cleaned and cut to a line.
pub fn short(s: &str) -> String {
    let t = clean_text(s);
    if t.chars().count() > TITLE_CHARS {
        format!("{}…", t.chars().take(TITLE_CHARS).collect::<String>())
    } else {
        t
    }
}

fn find_ci(hay: &[char], needle: &[char]) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    let eq = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase());
    (0..=hay.len() - needle.len()).find(|&i| needle.iter().enumerate().all(|(j, n)| eq(hay[i + j], *n)))
}

/// A short excerpt of `text` around the first case-insensitive match of
/// `query`, wrapped in highlight markers. Without a match, the start of the text.
pub fn snippet(text: &str, query: &str) -> String {
    let clean: Vec<char> = clean_text(text).chars().take(SNIPPET_SCAN).collect();
    let needle: Vec<char> = clean_text(query).chars().collect();
    let Some(at) = find_ci(&clean, &needle) else {
        let head: String = clean.iter().take(SNIPPET_RADIUS * 2).collect();
        return if clean.len() > SNIPPET_RADIUS * 2 { format!("{head}…") } else { head };
    };
    let end_match = at + needle.len();
    let start = at.saturating_sub(SNIPPET_RADIUS);
    let end = (end_match + SNIPPET_RADIUS).min(clean.len());
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    out.extend(&clean[start..at]);
    out.push(HL_START);
    out.extend(&clean[at..end_match]);
    out.push(HL_END);
    out.extend(&clean[end_match..end]);
    if end < clean.len() {
        out.push('…');
    }
    out
}

/// Snippet only when the match is in the body text, not just the title.
pub fn body_snippet(body: &str, query: &str) -> String {
    let s = snippet(body, query);
    if s.contains(HL_START) {
        s
    } else {
        String::new()
    }
}

/// Add one sub-source's items to `out`; a failing one is logged and skipped
/// so the others still show.
pub fn gather(out: &mut Vec<SearchItem>, name: &str, found: AppResult<Vec<SearchItem>>) {
    match found {
        Ok(mut v) => out.append(&mut v),
        Err(e) => log::warn!("search: {name} failed: {e}"),
    }
}
