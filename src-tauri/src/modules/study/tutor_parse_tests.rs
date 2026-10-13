use super::*;

/// Tuesday 13 Oct 2026.
fn day() -> NaiveDate {
    crate::core::day::parse("2026-10-13").unwrap()
}

pub(crate) const EXAMPLE_ONE: &str = "SAT: math 0 / rw 0
MISSES: none
CALC: Unit 1 0 sets done
PHYSICS: sheet done no (Worksheet 3.1: ramp cart and 20 kg crate finished); missed topics: forces on the wrong axis, sign convention vs declared positive direction (2nd day), leftover θ from a previous problem
NEXT: sign-convention habit, then the 5 kg block on the ramp (worksheet p.2); retry 16 Oct: ramp parts (b)–(d) cold, positive directions written first. Two-pulley retry still 15 Oct.";

pub(crate) const EXAMPLE_TWO: &str = "SAT: math 0 / rw 0
MISSES: none
CALC: Unit 1 (polynomial functions) 0 Albert sets done; 2 factored-form problems with me
PHYSICS: see 10:30 block
NEXT: standard-form polynomials (factor first) and average rate of change; retry 16 Oct: h(x) = −2(x+3)(x−1)²(x−5), end behavior, zeros, h(x) ≥ 0, no hints.";

#[test]
fn session_example_one() {
    let log = parse(EXAMPLE_ONE, day());
    assert_eq!((log.sat_math, log.sat_rw), (0, 0));
    assert!(log.misses.is_empty());
    let p = log.precalc.as_ref().unwrap();
    assert_eq!((p.unit, p.albert_sets), (Some(1), Some(0)));
    let ph = log.physics.as_ref().unwrap();
    assert_eq!(ph.sheet_done, Some(false));
    assert_eq!(
        ph.missed_topics,
        vec![
            "forces on the wrong axis",
            "sign convention vs declared positive direction (2nd day)",
            "leftover θ from a previous problem",
        ]
    );
    assert!(log.next.starts_with("sign-convention habit"));
    assert_eq!(log.retries.len(), 2);
    assert_eq!(log.retries[0].day, "2026-10-16");
    assert_eq!(log.retries[0].subject, "Physics");
    assert_eq!(log.retries[0].text, "ramp parts (b)–(d) cold, positive directions written first");
    assert_eq!(log.retries[1].day, "2026-10-15");
    assert_eq!(log.retries[1].text, "Two-pulley");
    assert_eq!(log.subject, "Physics");
    assert_eq!(log.lines.len(), 5);
    assert_eq!(log.lines[0], Line { label: "SAT".into(), text: "math 0 / rw 0".into() });
    assert!(log.warnings.is_empty(), "{:?}", log.warnings);
}

#[test]
fn session_example_two() {
    let log = parse(EXAMPLE_TWO, day());
    assert_eq!((log.sat_math, log.sat_rw), (0, 0));
    let p = log.precalc.as_ref().unwrap();
    assert_eq!((p.unit, p.albert_sets), (Some(1), Some(0)));
    let ph = log.physics.as_ref().unwrap();
    assert_eq!(ph.sheet_done, None);
    assert!(ph.missed_topics.is_empty());
    assert_eq!(log.retries.len(), 1);
    assert_eq!(log.retries[0].day, "2026-10-16");
    assert_eq!(log.retries[0].subject, "Calculus");
    assert_eq!(log.retries[0].text, "h(x) = −2(x+3)(x−1)²(x−5), end behavior, zeros, h(x) ≥ 0, no hints");
    assert_eq!(log.subject, "Calculus");
    assert!(log.warnings.is_empty(), "{:?}", log.warnings);
}

#[test]
fn markdown_fences_lowercase_and_reordering() {
    let raw = "Here is your summary:\n```\n**next:** retry tomorrow: the pulley\n- sat: 12 math, 8 rw\n> physics: sheet done yes; missed topics: pulleys\n## calc: unit 2 3 albert sets\n```";
    let log = parse(raw, day());
    assert_eq!((log.sat_math, log.sat_rw), (12, 8));
    assert_eq!(log.physics.as_ref().unwrap().sheet_done, Some(true));
    assert_eq!(log.physics.as_ref().unwrap().missed_topics, vec!["pulleys"]);
    let p = log.precalc.as_ref().unwrap();
    assert_eq!((p.unit, p.albert_sets), (Some(2), Some(3)));
    assert_eq!(log.retries.len(), 1);
    assert_eq!(log.retries[0].day, "2026-10-14");
    assert_eq!(log.lines[0], Line { label: String::new(), text: "Here is your summary:".into() });
    assert_eq!(log.lines[1].label, "next");
}

#[test]
fn misses_one_per_line_with_aliases_and_warnings() {
    let raw = "SAT: math 20 / rw 10
MISSES: adv math | careless error | dropped a sign
Geometry | concept | inscribed angle
info and ideas | misread
1. Algebra | vibes | ?
Cosmology | careless
3";
    let log = parse(raw, day());
    assert_eq!(
        log.misses,
        vec![
            Miss { domain: "Adv Math".into(), cause: "careless".into(), note: "dropped a sign".into() },
            Miss { domain: "Geo/Trig".into(), cause: "concept gap".into(), note: "inscribed angle".into() },
            Miss { domain: "Info & Ideas".into(), cause: "misread".into(), note: String::new() },
        ]
    );
    assert_eq!(log.warnings.len(), 3, "{:?}", log.warnings);
    assert!(log.warnings[0].contains("vibes"));
    assert!(log.warnings[1].contains("Cosmology"));
    assert_eq!(log.lines.iter().filter(|l| l.label == "MISSES").count(), 6);
    assert_eq!(log.subject, "SAT");
}

#[test]
fn swapped_miss_order_and_comma_form() {
    let log = parse("MISSES: careless | Algebra | sign\nMISSES: PSTD, timing, long table", day());
    assert_eq!(log.misses.len(), 2);
    assert_eq!(log.misses[0].domain, "Algebra");
    assert_eq!(log.misses[1], Miss { domain: "PSTD".into(), cause: "timing".into(), note: "long table".into() });
}

#[test]
fn inline_labels_on_one_line_are_split() {
    let log = parse("SAT: math 5 / rw 0 MISSES: none CALC: Unit 3 1 set done NEXT: retry Thu: unit circle", day());
    assert_eq!(log.sat_math, 5);
    assert_eq!(log.precalc.as_ref().unwrap().albert_sets, Some(1));
    assert_eq!(log.retries[0].day, "2026-10-15");
    assert_eq!(log.retries[0].subject, "Calculus");
}

#[test]
fn sat_counts_cap_and_unreadable_warns() {
    let log = parse("SAT: math 5000 / rw 3", day());
    assert_eq!((log.sat_math, log.sat_rw), (MAX_SAT_PER_SESSION, 3));
    assert_eq!(log.warnings.len(), 1);
    let log = parse("SAT: did some", day());
    assert_eq!((log.sat_math, log.sat_rw), (0, 0));
    assert_eq!(log.warnings.len(), 1);
    assert_eq!(parse("SAT: none", day()).warnings.len(), 0);
}

#[test]
fn sheet_variants() {
    let sheet = |t: &str| parse(&format!("PHYSICS: {t}"), day()).physics.unwrap().sheet_done;
    assert_eq!(sheet("sheet done no"), Some(false));
    assert_eq!(sheet("sheet done yes"), Some(true));
    assert_eq!(sheet("sheet done"), Some(true));
    assert_eq!(sheet("sheet: done"), Some(true));
    assert_eq!(sheet("sheet not done"), Some(false));
    assert_eq!(sheet("sheet: no"), Some(false));
    assert_eq!(sheet("see 10:30 block"), None);
}

#[test]
fn practice_sets_without_unit_warns() {
    let log = parse("CALC: two sets done", day());
    let p = log.precalc.unwrap();
    assert_eq!((p.unit, p.albert_sets), (None, Some(2)));
    assert_eq!(log.warnings.len(), 1);
}

#[test]
fn continuation_lines_join_their_section_and_other_subjects_are_kept() {
    let raw = "NEXT: the 5 kg block
on the ramp; retry 20 Oct: the block
HISTORY: retry Fri: treaty map";
    let log = parse(raw, day());
    assert_eq!(log.next, "the 5 kg block on the ramp; retry 20 Oct: the block");
    assert_eq!(log.lines.len(), 2);
    assert_eq!(log.retries.len(), 2);
    assert_eq!(log.retries[1], Retry { day: "2026-10-16".into(), subject: "History".into(), text: "treaty map".into() });
}

#[test]
fn duplicate_retries_across_sections_collapse() {
    let raw = "PHYSICS: retry 16 Oct: the incline\nNEXT: retry 16 Oct: the incline";
    assert_eq!(parse(raw, day()).retries.len(), 1);
}

#[test]
fn unlabelled_text_only_warns() {
    let log = parse("we did some stuff today", day());
    assert_eq!(log.lines.len(), 1);
    assert_eq!(log.warnings.len(), 1);
    assert_eq!(log.subject, "Study");
}
