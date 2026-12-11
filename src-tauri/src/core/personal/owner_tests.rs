//! The owner's git-ignored `personal/personal.toml` against git-ignored frozen
//! copies of what the compiled-in study and workouts data produced before they
//! moved into the config (`personal/schedule_frozen.txt`, `vocab_frozen.txt`,
//! `owner_frozen.toml`), so the owner's app keeps identical data. Skips when
//! the files are absent (any other clone).

use super::*;
use crate::modules::study::schedule;

fn owner() -> Option<PersonalConfig> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../personal/personal.toml");
    let Ok(text) = std::fs::read_to_string(path) else {
        eprintln!("owner_tests: no personal/personal.toml (not the owner's clone); skipping");
        return None;
    };
    Some(parse(&text).unwrap_or_else(|e| panic!("personal/personal.toml is invalid:\n{e}")))
}

fn render_block(b: &schedule::Block) -> String {
    let times = b.times.map(|(s, e)| format!("{}-{}", s.format("%H:%M"), e.format("%H:%M"))).unwrap_or_else(|| "-".into());
    format!("  {} | {} | {} | {} | {}\n", b.key, b.label, b.detail, b.group, times)
}

/// Every weekday with and without school, then its morning block.
fn render(s: &'static Schedule) -> String {
    let mut out = String::new();
    for dow in 0..7 {
        for school in [true, false] {
            let d = schedule::schedule_in(s, dow, school);
            out.push_str(&format!("dow {dow} school {school}: {}\n", d.label));
            for b in &d.blocks {
                out.push_str(&render_block(b));
            }
        }
        out.push_str(&format!("morning {dow}:\n"));
        if let Some(b) = schedule::morning_block_in(s, dow) {
            out.push_str(&render_block(&b));
        }
    }
    out
}

/// `personal/schedule_frozen.txt` (git-ignored, like personal.toml) is the
/// timetable the compiled schedule.rs produced before it read the config.
#[test]
fn the_owner_schedule_matches_the_frozen_timetable() {
    let Some(cfg) = owner() else { return };
    let Some(want) = frozen("schedule_frozen.txt") else { return };
    let cfg: &'static PersonalConfig = Box::leak(Box::new(cfg));
    assert_eq!(render(&cfg.study.schedule), want);
}

fn frozen(name: &str) -> Option<String> {
    std::fs::read_to_string(format!("{}/../personal/{name}", env!("CARGO_MANIFEST_DIR"))).ok()
}

fn label_key(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// The tutor subjects, the practice sections and the school's period rules,
/// rendered like `personal/vocab_frozen.txt` (from the compiled vocab.rs,
/// tutor_parse.rs and calendar.rs before they read the config).
fn render_vocab(s: &Study) -> String {
    let mut out = String::new();
    for t in &s.tutor.subjects {
        out.push_str(&format!("subject {}: {} | labels: {}\n", t.name, t.keywords.join(", "), t.labels.join(", ")));
    }
    let practice = s.courses.iter().filter(|c| c.albert).map(|c| ("albert", c)).chain(s.courses.iter().filter(|c| c.weekly_sheet).map(|c| ("weekly_sheet", c)));
    for (flag, c) in practice {
        let labels: Vec<String> = c.tutor_section.iter().chain(&c.tutor_aliases).map(|l| label_key(l)).collect();
        out.push_str(&format!("section {flag} {}: {}\n", c.short(), labels.join(", ")));
    }
    let slots: Vec<String> = crate::modules::study::calendar::slots_in(&s.school).into_iter().map(|(k, l)| format!("{k}={l}")).collect();
    out.push_str(&format!("slots: {}\n", slots.join(", ")));
    let sc = &s.school;
    let opt = |o: &Option<String>| o.clone().unwrap_or_default();
    out.push_str(&format!("free {}; tutorial {}; advisory {}; office {}\n", opt(&sc.free_period), opt(&sc.tutorial), opt(&sc.advisory), opt(&sc.office_marker)));
    out
}

#[test]
fn the_owner_vocabulary_and_school_match_the_frozen_copy() {
    let Some(cfg) = owner() else { return };
    let Some(want) = frozen("vocab_frozen.txt") else { return };
    assert_eq!(render_vocab(&cfg.study), want);
}

/// The `[workouts]` data compiled in before wave C, frozen in the git-ignored
/// `personal/owner_frozen.toml` (it is the owner's, so it stays out of the repo).
#[derive(serde::Deserialize)]
struct Frozen {
    workouts: Workouts,
}

fn frozen_workouts() -> Option<Workouts> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../personal/owner_frozen.toml");
    let Ok(text) = std::fs::read_to_string(path) else {
        eprintln!("owner_tests: no personal/owner_frozen.toml; skipping the workouts check");
        return None;
    };
    let f: Frozen = toml::from_str(&text).unwrap_or_else(|e| panic!("personal/owner_frozen.toml is invalid:\n{e}"));
    Some(f.workouts)
}

#[test]
fn workouts_match_the_frozen_seed() {
    let Some(cfg) = owner() else { return };
    let Some(want) = frozen_workouts() else { return };
    assert_eq!(cfg.workouts, want);
}
