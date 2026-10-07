//! Quick-capture input parsing. One line of text becomes a note, an agent
//! task (`>` prefix) or a workout set (`!` prefix, e.g. `! bench 80x8`).
//! Pure functions; `capture_submit` acts on the result.

use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Note,
    Agent,
    Workout,
}

impl Mode {
    #[cfg(test)]
    pub fn parse(s: &str) -> Option<Mode> {
        match s.trim().to_ascii_lowercase().as_str() {
            "note" => Some(Mode::Note),
            "agent" => Some(Mode::Agent),
            "workout" | "set" => Some(Mode::Workout),
            _ => None,
        }
    }
}

/// Split the mode prefix off a raw line. `> fix the tests` → (Agent, "fix the
/// tests"); `! bench 80x8` → (Workout, "bench 80x8"); anything else is a note
/// (a leading `# ` is kept: it means "new page" to the note handler).
pub fn parse_mode(raw: &str) -> (Mode, &str) {
    let t = raw.trim();
    if let Some(rest) = t.strip_prefix('>') {
        (Mode::Agent, rest.trim())
    } else if let Some(rest) = t.strip_prefix('!') {
        (Mode::Workout, rest.trim())
    } else {
        (Mode::Note, t)
    }
}

/// A note line that starts with `# ` creates a page with that title.
pub fn page_title(body: &str) -> Option<&str> {
    body.strip_prefix("# ").map(str::trim).filter(|t| !t.is_empty())
}

/// One logged set: which exercise (free text, empty = "the next unfinished
/// one"), the load and the reps.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SetSpec {
    pub query: String,
    /// Kilograms; `None` means bodyweight. With `added`, the load on top of
    /// bodyweight (`dips +10 x 8`).
    pub weight: Option<f64>,
    pub added: bool,
    pub reps: i64,
}

pub const MAX_WEIGHT: f64 = 2000.0;
pub const MAX_REPS: i64 = 1000;
const LB_TO_KG: f64 = 0.453_592;

fn set_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        // "<name> 80x8" | "<name> 80 kg x 8" | "<name> 185lb x 5" | "<name> +10 x 8"
        // | "<name> bw x 12" | "<name> x 12"; the name may be empty.
        Regex::new(
            r"(?ix)^\s*(?P<name>.*?)\s*(?:(?P<plus>\+)?\s*(?P<weight>\d+(?:[.,]\d+)?)\s*(?P<unit>kgs|kg|lbs|lb)?|(?P<bw>bw|bodyweight))?\s*[x×*]\s*(?P<reps>\d+)\s*(?:reps?)?\s*$",
        )
        .expect("set regex")
    })
}

/// Parse `bench 80x8`, `incline db 30 x 10`, `pull-ups bw x 12`, `dips +10 x 8`,
/// `dips x 12` (bodyweight) or a nameless `80kg x 8` / `bw x 12` (logged
/// against the next unfinished exercise). Pounds are converted to kg.
pub fn parse_set(body: &str) -> Result<SetSpec, String> {
    let caps = set_regex()
        .captures(body)
        .ok_or_else(|| "Write the set as 'bench 80x8', '80kg x 8', 'dips +10 x 8' or 'bw x 12'.".to_string())?;
    let query = caps.name("name").map(|m| m.as_str().trim()).unwrap_or("").to_string();
    let reps: i64 = caps["reps"].parse().map_err(|_| "Reps must be a whole number.".to_string())?;
    if !(1..=MAX_REPS).contains(&reps) {
        return Err(format!("Reps must be between 1 and {MAX_REPS}."));
    }
    let weight = match caps.name("weight") {
        None => None,
        Some(w) => {
            let mut kg: f64 = w.as_str().replace(',', ".").parse().map_err(|_| "Weight must be a number.".to_string())?;
            if matches!(caps.name("unit").map(|u| u.as_str().to_ascii_lowercase()).as_deref(), Some("lb" | "lbs")) {
                kg = (kg * LB_TO_KG * 2.0).round() / 2.0;
            }
            if !kg.is_finite() || !(0.0..=MAX_WEIGHT).contains(&kg) {
                return Err(format!("Weight must be between 0 and {MAX_WEIGHT} kg."));
            }
            Some(kg)
        }
    };
    let added = caps.name("plus").is_some() && weight.is_some();
    Ok(SetSpec { query, weight, added, reps })
}

/// "80 kg × 8", "+10 kg × 8", "bodyweight × 12".
pub fn describe_set(spec: &SetSpec) -> String {
    match spec.weight {
        None => format!("bodyweight × {}", spec.reps),
        Some(w) => {
            let plus = if spec.added { "+" } else { "" };
            format!("{plus}{} kg × {}", fmt_kg(w), spec.reps)
        }
    }
}

fn fmt_kg(w: f64) -> String {
    if w.fract() == 0.0 {
        format!("{w:.0}")
    } else {
        format!("{w}")
    }
}

/// An exercise in today's workout that a set could be logged against.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub key: String,
    /// The name shown today (after swaps).
    pub name: String,
    /// The programme name, also searched.
    pub alt_name: String,
    pub sets: i64,
    /// Index of the next empty set (0-based), `None` once every set is filled.
    pub next_index: Option<i64>,
    pub done: i64,
    /// Bodyweight or bodyweight-plus: a set needs no weight.
    pub bodyweight: bool,
}

fn norm(s: &str) -> String {
    s.to_lowercase().replace(['-', '_'], " ")
}

/// Exercises whose name, programme name or key contains every word of
/// `query`. An exact name match wins outright so "bench" is not ambiguous
/// between "Bench press" and "Incline bench" when one is literally "Bench".
/// An empty query means "the next exercise with an empty set".
pub fn match_candidates<'a>(cands: &'a [Candidate], query: &str) -> Vec<&'a Candidate> {
    let q = norm(query);
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.is_empty() {
        return cands.iter().find(|c| c.next_index.is_some()).into_iter().collect();
    }
    let q = words.join(" ");
    if let Some(exact) = cands.iter().find(|c| norm(&c.name) == q || norm(&c.alt_name) == q || norm(&c.key) == q) {
        return vec![exact];
    }
    cands
        .iter()
        .filter(|c| {
            let hay = format!("{} {} {}", norm(&c.name), norm(&c.alt_name), norm(&c.key));
            words.iter().all(|w| hay.contains(w))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_prefixes() {
        assert_eq!(parse_mode("  > fix the flaky test "), (Mode::Agent, "fix the flaky test"));
        assert_eq!(parse_mode("! bench 80x8"), (Mode::Workout, "bench 80x8"));
        assert_eq!(parse_mode("!bench 80x8"), (Mode::Workout, "bench 80x8"));
        assert_eq!(parse_mode("call the dentist"), (Mode::Note, "call the dentist"));
        assert_eq!(parse_mode("# Meeting notes"), (Mode::Note, "# Meeting notes"));
        assert_eq!(page_title("# Meeting notes"), Some("Meeting notes"));
        assert_eq!(page_title("#hashtag"), None);
        assert_eq!(page_title("# "), None);
        assert_eq!(Mode::parse("Set"), Some(Mode::Workout));
        assert_eq!(Mode::parse("nope"), None);
    }

    #[test]
    fn parses_weight_times_reps() {
        let set = |q: &str, w: Option<f64>, added: bool, reps: i64| SetSpec { query: q.into(), weight: w, added, reps };
        assert_eq!(parse_set("bench 80x8").unwrap(), set("bench", Some(80.0), false, 8));
        assert_eq!(parse_set("incline db 30 x 10").unwrap(), set("incline db", Some(30.0), false, 10));
        assert_eq!(parse_set("squat 100kgx5").unwrap(), set("squat", Some(100.0), false, 5));
        assert_eq!(parse_set("bench 80kg x 8").unwrap(), set("bench", Some(80.0), false, 8));
        assert_eq!(parse_set("curl 12.5 × 12").unwrap(), set("curl", Some(12.5), false, 12));
        assert_eq!(parse_set("squat 100kgs x 3").unwrap().weight, Some(100.0));
        assert_eq!(parse_set("curl 12,5 x 12 reps").unwrap().weight, Some(12.5));
    }

    #[test]
    fn parses_bodyweight_and_pounds() {
        let bw = |q: &str, reps: i64| SetSpec { query: q.into(), weight: None, added: false, reps };
        assert_eq!(parse_set("pull-ups bw x 12").unwrap(), bw("pull-ups", 12));
        assert_eq!(parse_set("dips bw x 12").unwrap(), bw("dips", 12));
        assert_eq!(parse_set("dips x 12").unwrap(), bw("dips", 12));
        assert_eq!(parse_set("chin ups bodyweight x 6").unwrap().weight, None);
        assert_eq!(parse_set("bench 185lb x 5").unwrap().weight, Some(84.0));
    }

    #[test]
    fn parses_added_load_on_bodyweight() {
        let s = parse_set("dips +10 x 8").unwrap();
        assert_eq!(s, SetSpec { query: "dips".into(), weight: Some(10.0), added: true, reps: 8 });
        assert_eq!(describe_set(&s), "+10 kg × 8");
        assert_eq!(parse_set("pull-ups + 2.5kg x 6").unwrap().weight, Some(2.5));
    }

    #[test]
    fn nameless_sets_target_the_next_exercise() {
        let s = parse_set("80kg x 8").unwrap();
        assert_eq!(s, SetSpec { query: "".into(), weight: Some(80.0), added: false, reps: 8 });
        assert_eq!(describe_set(&s), "80 kg × 8");
        let s = parse_set("bw x 12").unwrap();
        assert_eq!(s, SetSpec { query: "".into(), weight: None, added: false, reps: 12 });
        assert_eq!(describe_set(&s), "bodyweight × 12");
        assert_eq!(parse_set("x 5").unwrap().weight, None);
    }

    #[test]
    fn rejects_malformed_or_out_of_range_sets() {
        assert!(parse_set("bench").is_err());
        assert!(parse_set("bench 80").is_err());
        assert!(parse_set("bench 80x0").is_err());
        assert!(parse_set("bench 5000x5").is_err());
        assert!(parse_set("").is_err());
    }

    fn cands() -> Vec<Candidate> {
        let c = |key: &str, name: &str| Candidate {
            key: key.into(),
            name: name.into(),
            alt_name: name.into(),
            sets: 3,
            next_index: Some(0),
            done: 0,
            bodyweight: false,
        };
        let mut finished = c("squat", "Back squat");
        finished.next_index = None;
        finished.done = 3;
        vec![finished, c("bench_press", "Bench press"), c("incline_db_press", "Incline DB press"), c("pull_ups", "Pull-ups"), c("bench", "Bench")]
    }

    #[test]
    fn matches_by_words_and_prefers_exact_names() {
        let all = cands();
        let m = match_candidates(&all, "bench");
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].key, "bench");
        let m = match_candidates(&all, "press");
        assert_eq!(m.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(), vec!["bench_press", "incline_db_press"]);
        let m = match_candidates(&all, "incline press");
        assert_eq!(m.len(), 1);
        assert_eq!(match_candidates(&all, "pull ups").len(), 1);
        assert!(match_candidates(&all, "deadlift").is_empty());
        assert_eq!(match_candidates(&all, "  Bench   PRESS ")[0].key, "bench_press");
    }

    #[test]
    fn empty_query_picks_the_first_exercise_with_an_empty_set() {
        let all = cands();
        let m = match_candidates(&all, "   ");
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].key, "bench_press", "the finished squat is skipped");
        let done: Vec<Candidate> = all.iter().cloned().map(|mut c| { c.next_index = None; c }).collect();
        assert!(match_candidates(&done, "").is_empty());
    }
}
