//! Model routing. The owner's rule: never run an agent on a model below Opus 5.5;
//! Fable 5.1 is for deep diagnosis and hard analysis. `Auto` (the default) reads
//! the prompt and picks Fable when it signals hard work, Opus otherwise. Pure
//! functions only, so the composer preview and the run record agree.

use std::fmt;
use std::str::FromStr;

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use serde::{Deserialize, Serialize};

pub const OPUS_ID: &str = "claude-opus-5-5";
pub const FABLE_ID: &str = "claude-fable-5-1";

/// What a thread, mail rule, repo or the global default can hold: a fixed
/// model, or `Auto` to let each prompt decide. Stored in
/// `agents_threads.model` and `agents_mail_rules.model`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ModelChoice {
    #[default]
    Auto,
    Opus,
    Fable,
}

impl ModelChoice {
    pub fn as_str(self) -> &'static str {
        match self {
            ModelChoice::Auto => "auto",
            ModelChoice::Opus => "opus",
            ModelChoice::Fable => "fable",
        }
    }
}

impl fmt::Display for ModelChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ModelChoice {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        Ok(match s {
            "auto" => ModelChoice::Auto,
            "opus" => ModelChoice::Opus,
            "fable" => ModelChoice::Fable,
            _ => return Err(()),
        })
    }
}

impl FromSql for ModelChoice {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        v.as_str()?.parse().map_err(|()| FromSqlError::InvalidType)
    }
}

impl ToSql for ModelChoice {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(self.as_str()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Route {
    pub choice: ModelChoice,
    /// CLI model id passed to `--model`.
    pub model: String,
    /// "Fable 5.1" / "Opus 5.5".
    pub label: String,
    /// Short reason shown in the composer, e.g. "looks like diagnosis".
    pub reason: String,
}

impl Route {
    /// "Fable — looks like diagnosis".
    pub fn summary(&self) -> String {
        format!("{} — {}", short_name(&self.model), self.reason)
    }
}

/// Map any stored model value to a CLI id. Anything unknown or lower than Opus
/// (legacy "sonnet"/"haiku" rows) becomes Opus: never route below Opus 5.5.
pub fn cli_id(choice_or_id: &str) -> &'static str {
    match choice_or_id.trim().to_ascii_lowercase().as_str() {
        "fable" | FABLE_ID => FABLE_ID,
        _ => OPUS_ID,
    }
}

pub fn label(model_id: &str) -> &'static str {
    if model_id == FABLE_ID { "Fable 5.1" } else { "Opus 5.5" }
}

fn short_name(model_id: &str) -> &'static str {
    if model_id == FABLE_ID { "Fable" } else { "Opus" }
}

/// Signals of hard work, checked in order; the first hit names the reason.
/// Each entry: (reason, single-word stems matched as word prefixes, phrases).
const SIGNALS: &[(&str, &[&str], &[&str])] = &[
    (
        "looks like diagnosis",
        &["debug", "diagnos", "crash", "panic", "segfault", "deadlock", "flaky", "flake", "intermittent", "regression", "racy", "investigat", "bisect"],
        &["root cause", "race condition", "memory leak", "doesn't work", "does not work", "stopped working"],
    ),
    (
        "looks like a performance investigation",
        &["performance", "profil", "bottleneck", "latenc", "slow", "jank", "leak"],
        &["takes too long", "too slow"],
    ),
    ("looks like architecture work", &["architect", "redesign"], &["system design", "design doc", "trade-off", "tradeoff"]),
    ("looks like a security audit", &["security", "vulnerab", "cve", "exploit"], &["threat model", "security audit"]),
    ("looks like a migration", &["migrat"], &[]),
];

/// Exact single words (not prefixes) that signal diagnosis.
const DIAGNOSIS_WORDS: &[&str] = &["why", "race", "races", "hang", "hangs", "audit"];

/// Words that turn "refactor" into a large refactor.
const LARGE_SCOPE: &[&str] = &["large", "across", "entire", "whole", "codebase", "every", "all", "module", "modules", "overhaul"];

fn words(prompt: &str) -> Vec<String> {
    prompt
        .to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// The reason Fable should take this prompt, or None for routine work.
pub fn hard_work_reason(prompt: &str) -> Option<&'static str> {
    let lower = prompt.to_lowercase();
    let ws = words(prompt);
    let has_stem = |stem: &str| ws.iter().any(|w| w.starts_with(stem));
    for (reason, stems, phrases) in SIGNALS {
        if stems.iter().any(|s| has_stem(s)) || phrases.iter().any(|p| lower.contains(p)) {
            return Some(reason);
        }
    }
    if ws.iter().any(|w| DIAGNOSIS_WORDS.contains(&w.as_str())) {
        return Some("looks like diagnosis");
    }
    let refactor = has_stem("refactor") || has_stem("rewrite") || has_stem("restructur");
    if refactor && ws.iter().any(|w| LARGE_SCOPE.contains(&w.as_str())) {
        return Some("looks like a large refactor");
    }
    None
}

/// Pick the model for a run. `choice` is the thread's choice; `previous` is the
/// CLI id of the thread's last run, so an Auto follow-up such as "yes, go ahead"
/// stays on the model that did the earlier work unless it signals hard work.
pub fn route(choice: ModelChoice, prompt: &str, previous: Option<&str>) -> Route {
    let (model, reason): (&str, String) = match choice {
        ModelChoice::Opus => (OPUS_ID, "chosen for this thread".into()),
        ModelChoice::Fable => (FABLE_ID, "chosen for this thread".into()),
        ModelChoice::Auto => match (hard_work_reason(prompt), previous.map(cli_id)) {
            (Some(r), _) => (FABLE_ID, r.into()),
            (None, Some(prev)) => (prev, "same as the last run".into()),
            (None, None) => (OPUS_ID, "routine work".into()),
        },
    };
    Route { choice, model: model.into(), label: label(model).into(), reason }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_picks_fable_for_hard_work() {
        let cases = [
            ("Why does the login screen crash on launch?", "looks like diagnosis"),
            ("Debug the flaky upload test", "looks like diagnosis"),
            ("There is a race in the queue", "looks like diagnosis"),
            ("Investigate the slow startup", "looks like diagnosis"),
            ("Profile the home page; it takes too long", "looks like a performance investigation"),
            ("Propose an architecture for sync", "looks like architecture work"),
            ("Run a security audit of the hooks receiver", "looks like a security audit"),
            ("Refactor the whole agents module", "looks like a large refactor"),
            ("Migrate the store to the new schema", "looks like a migration"),
        ];
        for (p, reason) in cases {
            let r = route(ModelChoice::Auto, p, None);
            assert_eq!(r.model, FABLE_ID, "{p}");
            assert_eq!(r.reason, reason, "{p}");
        }
    }

    #[test]
    fn auto_picks_opus_for_routine_work() {
        for p in ["Add a dark mode toggle to Settings", "Rename the button to Save", "Refactor this function", "Write tests for format.ts"] {
            let r = route(ModelChoice::Auto, p, None);
            assert_eq!(r.model, OPUS_ID, "{p}");
            assert_eq!(r.reason, "routine work");
        }
    }

    #[test]
    fn word_matching_avoids_substrings() {
        assert_eq!(hard_work_reason("Make the spacing perfect"), None);
        assert_eq!(hard_work_reason("Add support to the importer"), None);
        assert_eq!(hard_work_reason("Add a graceful fallback"), None);
        assert_eq!(hard_work_reason("Show whyte's name"), None);
    }

    #[test]
    fn explicit_choice_overrides_auto() {
        assert_eq!(route(ModelChoice::Opus, "why does it crash", None).model, OPUS_ID);
        assert_eq!(route(ModelChoice::Fable, "rename a button", None).model, FABLE_ID);
        assert_eq!(route(ModelChoice::Fable, "x", None).reason, "chosen for this thread");
    }

    #[test]
    fn auto_follow_up_keeps_previous_model() {
        let r = route(ModelChoice::Auto, "yes, go ahead", Some(FABLE_ID));
        assert_eq!((r.model.as_str(), r.reason.as_str()), (FABLE_ID, "same as the last run"));
        assert_eq!(route(ModelChoice::Auto, "why is it failing now?", Some(OPUS_ID)).model, FABLE_ID);
    }

    #[test]
    fn never_below_opus() {
        assert_eq!(cli_id("sonnet"), OPUS_ID);
        assert_eq!(cli_id("haiku"), OPUS_ID);
        assert_eq!(cli_id("claude-sonnet-5-5"), OPUS_ID);
        assert!("sonnet".parse::<ModelChoice>().is_err(), "a legacy model is never a choice");
        assert_eq!(route(ModelChoice::Auto, "ok", Some("sonnet")).model, OPUS_ID);
    }

    #[test]
    fn choices_keep_their_wire_strings() {
        let all = [ModelChoice::Auto, ModelChoice::Opus, ModelChoice::Fable];
        let wire = ["auto", "opus", "fable"];
        assert_eq!(serde_json::to_value(all).unwrap(), serde_json::json!(wire));
        for (choice, s) in all.into_iter().zip(wire) {
            assert_eq!(choice.as_str(), s);
            assert_eq!(s.parse::<ModelChoice>(), Ok(choice));
            assert_eq!(route(choice, "x", None).choice, choice);
        }
        assert!(serde_json::from_str::<ModelChoice>("\"sonnet\"").is_err());
        assert_eq!(ModelChoice::default(), ModelChoice::Auto);
    }

    #[test]
    fn summary_reads_well() {
        assert_eq!(route(ModelChoice::Auto, "debug this", None).summary(), "Fable — looks like diagnosis");
        assert_eq!(label(OPUS_ID), "Opus 5.5");
    }
}
