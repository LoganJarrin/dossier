//! Study vocabulary, one list each: the tracked course kinds (from the
//! personal config, with the names and title words that identify them), SAT
//! sections, domains and causes, the content lists, and the aliases and
//! keywords the tutor-session parser uses to read loose text into them. The
//! database CHECK constraints repeat some of the fixed lists; a new value
//! needs a migration too.

use crate::core::personal::{self, Course, TutorSubject};

/// The subject of a session with only SAT activity, and of one with nothing recognisable.
pub const SAT: &str = "SAT";
pub const STUDY: &str = "Study";

/// The tracked courses from `[[study.courses]]`, in matching order: a title
/// naming two courses' words belongs to the first. `kind` is stored in
/// `study_courses.kind` and resource groups; `name` is the seeded course name
/// and the fallback when no course carries the kind.
pub fn courses() -> &'static [Course] {
    &personal::get().study.courses
}

pub fn course_kinds() -> Vec<&'static str> {
    courses().iter().map(|c| c.kind.as_str()).collect()
}

/// Resource links are grouped by course kind, plus SAT.
pub fn resource_groups() -> Vec<&'static str> {
    course_kinds().into_iter().chain(["sat"]).collect()
}

pub const RESOURCE_SECTIONS: [&str; 5] = ["channel", "primary", "unit", "extra", "link"];
pub const TIMELINE_LISTS: [&str; 3] = ["sat", "apps", "build"];

pub fn course_kind(key: &str) -> Option<&'static Course> {
    courses().iter().find(|c| c.kind == key)
}

/// The tracked course kind a class or event title names, if any.
pub fn course_kind_of(title: &str) -> Option<&'static str> {
    kind_in(courses(), title)
}

/// The course whose practice sets (`albert_units`) the tutor summary can mark.
pub fn albert_course() -> Option<&'static Course> {
    courses().iter().find(|c| c.albert)
}

/// The course with the ungraded weekly sheet.
pub fn sheet_course() -> Option<&'static Course> {
    courses().iter().find(|c| c.weekly_sheet)
}

fn kind_in<'a>(courses: &'a [Course], title: &str) -> Option<&'a str> {
    let t = title.to_lowercase();
    courses.iter().find(|c| c.title_words.iter().any(|w| t.contains(w.as_str()))).map(|c| c.kind.as_str())
}

/// A SAT section, as stored in `study_sat_count_log.section`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum SatSection {
    Math,
    /// Reading and Writing.
    Rw,
}

impl SatSection {
    pub const ALL: [SatSection; 2] = [SatSection::Math, SatSection::Rw];

    pub fn as_str(self) -> &'static str {
        match self {
            SatSection::Math => "math",
            SatSection::Rw => "rw",
        }
    }
}

impl std::fmt::Display for SatSection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for SatSection {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        Ok(match s {
            "math" => SatSection::Math,
            "rw" => SatSection::Rw,
            _ => return Err(()),
        })
    }
}

impl rusqlite::types::FromSql for SatSection {
    fn column_result(v: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        v.as_str()?.parse().map_err(|()| rusqlite::types::FromSqlError::InvalidType)
    }
}

impl rusqlite::types::ToSql for SatSection {
    fn to_sql(&self) -> rusqlite::Result<rusqlite::types::ToSqlOutput<'_>> {
        Ok(rusqlite::types::ToSqlOutput::from(self.as_str()))
    }
}

/// Cause taxonomy for a missed SAT question. Concept gap and careless need opposite fixes.
pub const CAUSES: [&str; 4] = ["misread", "concept gap", "timing", "careless"];

/// College Board content domains, Math first then Reading & Writing.
pub const DOMAINS: [&str; 8] = [
    "Algebra",
    "Adv Math",
    "PSTD",
    "Geo/Trig",
    "Info & Ideas",
    "Craft & Structure",
    "Expr of Ideas",
    "Std Eng Conv",
];

/// Lowercase, `&` → "and", everything but letters and digits dropped, so
/// "Info & Ideas", "info and ideas" and "INFO/IDEAS" compare equal-ish.
fn key(s: &str) -> String {
    s.to_lowercase().replace('&', "and").chars().filter(|c| c.is_alphanumeric()).collect()
}

const DOMAIN_ALIASES: &[(&str, &[&str])] = &[
    ("Algebra", &["algebra", "alg", "linear", "linearequations"]),
    ("Adv Math", &["advmath", "advancedmath", "advanced", "advmaths", "nonlinear"]),
    (
        "PSTD",
        &[
            "pstd",
            "psda",
            "psd",
            "problemsolving",
            "problemsolvinganddataanalysis",
            "problemsolvinganddata",
            "problemsolvingdataanalysis",
            "dataanalysis",
            "data",
            "stats",
            "statistics",
        ],
    ),
    (
        "Geo/Trig",
        &["geotrig", "geo", "geometry", "trig", "trigonometry", "geometryandtrigonometry", "geometrytrig", "geoandtrig"],
    ),
    ("Info & Ideas", &["infoandideas", "infoideas", "informationandideas", "informationideas", "info", "ii"]),
    ("Craft & Structure", &["craftandstructure", "craftstructure", "craft", "cs", "words in context", "wic"]),
    ("Expr of Ideas", &["exprofideas", "expressionofideas", "exprideas", "expression", "eoi", "transitions", "rhetoricalsynthesis"]),
    (
        "Std Eng Conv",
        &[
            "stdengconv",
            "standardenglishconventions",
            "standardenglish",
            "conventions",
            "sec",
            "grammar",
            "punctuation",
            "boundaries",
        ],
    ),
];

const CAUSE_ALIASES: &[(&str, &[&str])] = &[
    ("misread", &["misread", "misreading", "misreadit", "misreadthequestion", "readwrong", "misunderstood"]),
    (
        "concept gap",
        &["conceptgap", "concept", "concepts", "conceptual", "gap", "knowledgegap", "didntknow", "dontknow", "content"],
    ),
    ("timing", &["timing", "time", "rushed", "rush", "outoftime", "ranoutoftime", "slow", "tooslow", "timepressure"]),
    (
        "careless",
        &["careless", "carelesserror", "carelessmistake", "sloppy", "silly", "sillymistake", "arithmetic", "slip"],
    ),
];

fn lookup(value: &str, canon: &[&'static str], aliases: &[(&'static str, &[&str])]) -> Option<&'static str> {
    let k = key(value);
    if k.is_empty() {
        return None;
    }
    if let Some(c) = canon.iter().find(|c| key(c) == k) {
        return Some(*c);
    }
    aliases.iter().find(|(_, list)| list.iter().any(|a| key(a) == k)).map(|(c, _)| *c)
}

/// One of [`DOMAINS`], matched case-insensitively and through common aliases.
pub fn domain(value: &str) -> Option<&'static str> {
    lookup(value, &DOMAINS, DOMAIN_ALIASES)
}

/// One of [`CAUSES`], matched case-insensitively and through common aliases.
pub fn cause(value: &str) -> Option<&'static str> {
    lookup(value, &CAUSES, CAUSE_ALIASES)
}

/// The tutor parser's subjects from `[study.tutor]`, in order.
fn subjects() -> &'static [TutorSubject] {
    &personal::get().study.tutor.subjects
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn hits(lower: &str, ws: &[String], keywords: &[String]) -> usize {
    keywords
        .iter()
        .filter(|k| {
            let k: &str = k.as_str();
            if k.chars().all(char::is_alphanumeric) {
                ws.iter().any(|w| w == k || (k.chars().count() >= 5 && w.starts_with(k)))
            } else {
                lower.contains(k)
            }
        })
        .count()
}

/// Keyword score per subject for `text`, highest first; zero scores dropped.
/// A keyword with a space or symbol matches as a substring; a plain word
/// matches a whole word, or a word prefix when it is five letters or longer
/// ("polynom" ↔ "polynomials").
pub fn subject_scores(text: &str) -> Vec<(&'static str, usize)> {
    scores_in(subjects(), text)
}

fn scores_in<'a>(subjects: &'a [TutorSubject], text: &str) -> Vec<(&'a str, usize)> {
    let lower = text.to_lowercase();
    let ws = words(text);
    let mut out: Vec<(&'a str, usize)> = subjects
        .iter()
        .map(|s| (s.name.as_str(), hits(&lower, &ws, &s.keywords)))
        .filter(|(_, n)| *n > 0)
        .collect();
    out.sort_by(|a, b| b.1.cmp(&a.1));
    out
}

/// The single best subject for `text`, or None on no hits or a tie at the top.
pub fn guess_subject(text: &str) -> Option<&'static str> {
    let scores = subject_scores(text);
    match scores.as_slice() {
        [] => None,
        [(s, _)] => Some(*s),
        [(a, x), (_, y), ..] if x > y => Some(*a),
        _ => None,
    }
}

/// The subject a section label names: by its name or a keyword, then by one
/// of its other `labels` ("PHYSICS", "Pre-calc", "AP Physics 1").
pub fn subject_for_label(label: &str) -> Option<&'static str> {
    label_in(subjects(), label)
}

fn label_in<'a>(subjects: &'a [TutorSubject], label: &str) -> Option<&'a str> {
    let k = key(label);
    subjects
        .iter()
        .find(|s| key(&s.name) == k || s.keywords.iter().any(|kw| key(kw) == k))
        .or_else(|| subjects.iter().find(|s| s.labels.iter().any(|l| key(l) == k)))
        .map(|s| s.name.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sat_sections_keep_their_wire_strings() {
        let wire = ["math", "rw"];
        assert_eq!(serde_json::to_value(SatSection::ALL).unwrap(), serde_json::json!(wire));
        for (section, s) in SatSection::ALL.into_iter().zip(wire) {
            assert_eq!(section.as_str(), s);
            assert_eq!(s.parse::<SatSection>(), Ok(section));
        }
        assert!("essay".parse::<SatSection>().is_err());
        assert!(serde_json::from_str::<SatSection>("\"essay\"").is_err());
    }

    #[test]
    fn domains_match_canon_case_and_aliases() {
        assert_eq!(domain("Algebra"), Some("Algebra"));
        assert_eq!(domain("adv math"), Some("Adv Math"));
        assert_eq!(domain("Advanced Math"), Some("Adv Math"));
        assert_eq!(domain("geometry"), Some("Geo/Trig"));
        assert_eq!(domain("GEO/TRIG"), Some("Geo/Trig"));
        assert_eq!(domain("info and ideas"), Some("Info & Ideas"));
        assert_eq!(domain("Info & Ideas"), Some("Info & Ideas"));
        assert_eq!(domain("craft & structure"), Some("Craft & Structure"));
        assert_eq!(domain("expression of ideas"), Some("Expr of Ideas"));
        assert_eq!(domain("standard english conventions"), Some("Std Eng Conv"));
        assert_eq!(domain("problem solving and data analysis"), Some("PSTD"));
        assert_eq!(domain("vibes"), None);
        assert_eq!(domain(""), None);
    }

    #[test]
    fn causes_match_canon_and_aliases() {
        assert_eq!(cause("Careless"), Some("careless"));
        assert_eq!(cause("careless error"), Some("careless"));
        assert_eq!(cause("concept"), Some("concept gap"));
        assert_eq!(cause("Concept Gap"), Some("concept gap"));
        assert_eq!(cause("ran out of time"), Some("timing"));
        assert_eq!(cause("misread"), Some("misread"));
        assert_eq!(cause("bad luck"), None);
    }

    #[test]
    fn course_kinds_from_titles() {
        assert_eq!(course_kind_of("Calculus (1)"), Some("precalc"));
        assert_eq!(course_kind_of("Physics Test"), Some("physics"));
        assert_eq!(course_kind_of("World History Summative"), Some("history"));
        assert_eq!(course_kind_of("English 11 (1)"), None);
        assert_eq!(resource_groups(), ["precalc", "physics", "history", "sat"]);
        assert_eq!(course_kind("physics").map(|k| k.name.as_str()), Some("Physics"));
    }

    #[test]
    fn the_first_course_whose_words_match_wins() {
        let course = |kind: &str, words: &[&str]| Course {
            name: kind.into(),
            kind: kind.into(),
            title_words: words.iter().map(|w| w.to_string()).collect(),
            ..Default::default()
        };
        let list = [course("calc", &["calc"]), course("physics", &["physics"])];
        assert_eq!(kind_in(&list, "Calc-based Physics"), Some("calc"));
        assert_eq!(kind_in(&list, "PHYSICS lab"), Some("physics"));
        assert_eq!(kind_in(&[], "Physics"), None);
    }

    #[test]
    fn subjects_from_keywords_and_labels() {
        assert_eq!(guess_subject("the 50 kg incline, forces on the wrong axis"), Some("Physics"));
        assert_eq!(guess_subject("h(x) = −3(x+1)(x−4)², end behavior, zeros"), Some("Calculus"));
        assert_eq!(guess_subject("standard-form polynomials (factor first)"), Some("Calculus"));
        assert_eq!(guess_subject("Saturday plans"), None, "\"sat\" only matches as a whole word");
        assert_eq!(guess_subject("nothing relevant"), None);
        assert_eq!(subject_for_label("PHYSICS"), Some("Physics"));
        assert_eq!(subject_for_label("Calc"), Some("Calculus"));
        assert_eq!(subject_for_label("history"), Some("History"));
        assert_eq!(subject_for_label("Spanish II"), Some("Spanish"));
        assert_eq!(subject_for_label("NEXT"), None);
    }

    #[test]
    fn a_name_or_keyword_beats_another_subject_s_label() {
        let subject = |name: &str, keywords: &[&str], labels: &[&str]| TutorSubject {
            name: name.into(),
            keywords: keywords.iter().map(|k| k.to_string()).collect(),
            labels: labels.iter().map(|l| l.to_string()).collect(),
        };
        let list = [subject("Math", &["algebra"], &["physics"]), subject("Physics", &["physics"], &[])];
        assert_eq!(label_in(&list, "Physics"), Some("Physics"));
        assert_eq!(label_in(&list, "ALGEBRA"), Some("Math"));
        assert_eq!(scores_in(&list, "algebra and physics, physics"), [("Math", 1), ("Physics", 1)]);
    }
}
