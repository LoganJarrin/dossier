use super::*;
use crate::modules::workouts::program::current_builtin;
/// The fixed test split (`program/test_split.toml`).
fn builtin_program() -> Vec<WorkoutDay> {
    crate::modules::workouts::program::test_split()
}

fn one(line: &str) -> ParsedExercise {
    let p = parse(&format!("## Mon: Day\n{line}\n")).unwrap_or_else(|e| panic!("{line}: {e:?}"));
    p.days[0].exercises[0].clone()
}

fn line_err(text: &str) -> Vec<LineError> {
    parse(text).expect_err("should not parse")
}

fn sc(sets: i64, lo: i64, hi: i64) -> Option<Scheme> {
    Some(Scheme { sets, rep_low: lo, rep_high: hi })
}

/// What `parse(to_text(p))` must give back for each exercise.
fn assert_round_trip(p: &[WorkoutDay]) {
    let text = to_text(p);
    let parsed = parse(&text).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    assert_eq!(parsed.days.len(), p.len());
    for (d, pd) in p.iter().zip(&parsed.days) {
        assert_eq!((pd.dow, pd.title.as_str(), pd.tag.as_str()), (Some(d.dow), d.title.as_str(), d.tag.as_str()));
        assert_eq!(pd.exercises.len(), d.exercises.len(), "{}", d.title);
        for (e, pe) in d.exercises.iter().zip(&pd.exercises) {
            assert_eq!(pe.name, e.name);
            assert_eq!(pe.scheme, sc(e.sets, e.rep_low, e.rep_high), "{}", e.name);
            assert_eq!(pe.mode, e.mode, "{}", e.name);
            assert_eq!(pe.muscle.as_deref(), Some(muscle_of(e).as_str()), "{}", e.name);
            assert_eq!(pe.note, e.note, "{}", e.name);
            assert_eq!(pe.variants, e.variants, "{}", e.name);
        }
    }
    assert_eq!(to_text(p), text, "stable");
}

#[test]
fn builtin_splits_round_trip() {
    assert_round_trip(&builtin_program());
    assert_round_trip(&current_builtin());
}

#[test]
fn awkward_names_and_notes_round_trip() {
    let mut p = builtin_program();
    p[0].title = "Upper - Heavy".into();
    p[0].tag = String::new();
    let e = &mut p[0].exercises[0];
    e.name = "Back extension (loaded)".into();
    e.note = Some("Don't skimp — side delts 4x/week, 3x10 | pause".into());
    e.variants = vec!["Hip thrust".into(), "RDL".into()];
    p[0].exercises[1].name = "5x5 squat".into();
    assert_round_trip(&p);
}

#[test]
fn reads_the_documented_forms() {
    let e = one("Bench Press 3x6-8 [load] (chest) — note");
    assert_eq!((e.name.as_str(), e.scheme, e.mode, e.muscle.as_deref(), e.note.as_deref()), ("Bench Press", sc(3, 6, 8), LoadMode::Weighted, Some("chest"), Some("note")));
    let e = one("Incline DB Press 3x8-12 (chest) | variants: Incline Smith");
    assert_eq!(e.variants, vec!["Incline Smith"]);
    assert_eq!(e.note, None);
}

#[test]
fn tolerant_of_spacing_and_symbols() {
    assert_eq!(one("Bench   Press   3 × 6 – 8").scheme, sc(3, 6, 8));
    assert_eq!(one("Bench 3X8").scheme, sc(3, 8, 8));
    assert_eq!(one("Bench 3*8 to 10 reps").scheme, sc(3, 8, 10));
    assert_eq!(one("Bench 3x10-6").scheme, sc(3, 6, 10), "a reversed range is read low to high");
    let e = one("  - Pull-ups 4x6-12  [ BW + ]  ( Back )  —   wide grip  ");
    assert_eq!((e.name.as_str(), e.mode, e.muscle.as_deref(), e.note.as_deref()), ("Pull-ups", LoadMode::BwPlus, Some("back"), Some("wide grip")));
    let e = one("2. Dips 3x8—slow");
    assert_eq!((e.name.as_str(), e.note.as_deref()), ("Dips", Some("slow")));
    assert_eq!(one("Dips 3x8 [bw] -- slow").note.as_deref(), Some("slow"));
    assert_eq!(one("Leg raise 3x12 (abs) [bodyweight]").mode, LoadMode::Bw);
}

#[test]
fn optional_parts_may_be_missing() {
    let e = one("Dips");
    assert_eq!((e.name.as_str(), e.scheme, e.mode, e.muscle, e.note), ("Dips".into(), None, LoadMode::Weighted, None, None));
    let e = one("Dips [bw] (chest) — lean forward");
    assert_eq!((e.name.as_str(), e.mode, e.muscle.as_deref(), e.note.as_deref()), ("Dips", LoadMode::Bw, Some("chest"), Some("lean forward")));
    assert_eq!(one("Back extension (loaded)").name, "Back extension (loaded)", "an unknown muscle stays in the name");
    assert_eq!(one("Pull-ups / pulldown | Pull-ups, Lat pulldown").variants, vec!["Pull-ups", "Lat pulldown"]);
}

#[test]
fn note_first_then_variants() {
    let e = one("Row 3x10 — squeeze | variants: Cable row; T-bar row");
    assert_eq!(e.note.as_deref(), Some("squeeze"));
    assert_eq!(e.variants, vec!["Cable row", "T-bar row"]);
    let e = one("Row 3x10 | variants: Cable row — keep it | strict");
    assert_eq!(e.note.as_deref(), Some("keep it | strict"));
}

#[test]
fn headings() {
    let p = parse("## Push — chest day\n## monday: Legs\n## Thurs · Pull — back\n## Sat\n# a comment\n// another\n").unwrap();
    let h: Vec<_> = p.days.iter().map(|d| (d.dow, d.title.as_str(), d.tag.as_str())).collect();
    assert_eq!(h, vec![(None, "Push", "chest day"), (Some(1), "Legs", ""), (Some(4), "Pull", "back"), (Some(6), "Saturday", "")]);
    let p = parse("## Monster day\n## Weds: Arms\n").unwrap();
    assert_eq!((p.days[0].dow, p.days[0].title.as_str()), (None, "Monster day"));
    assert_eq!(p.days[1].dow, Some(3));
}

#[test]
fn crlf_and_blank_lines() {
    let p = parse("\r\n## Mon: A\r\n\r\nBench 3x5\r\n").unwrap();
    assert_eq!(p.days[0].exercises[0].scheme, sc(3, 5, 5));
}

#[test]
fn reports_every_bad_line() {
    let errs = line_err("Bench 3x5\n## Mon: A\nCurl 3x8 (upper chest)\nRow 0x8\nPress 21x8\nFly 3x8 junk here\n## Mon: B\n##\n");
    let lines: Vec<u32> = errs.iter().map(|e| e.line).collect();
    assert_eq!(lines, vec![1, 3, 4, 5, 6, 7, 8]);
    assert!(errs[1].message.contains("upper chest"));
    assert!(errs[5].message.contains("line 2"), "{}", errs[5].message);
}

#[test]
fn limits() {
    assert_eq!(line_err("")[0].line, 1);
    let eight: String = (0..8).map(|i| format!("## Day {i}\n")).collect();
    assert_eq!(line_err(&eight)[0].line, 8);
    assert!(parse(&format!("## A\n{} 3x8\n", "n".repeat(121))).is_err());
    assert!(parse(&format!("## A\nX 3x8 — {}\n", "n".repeat(301))).is_err());
    assert!(parse("## A\nX 3x8 | a,b,c,d,e,f,g,h,i,j,k\n").is_err());
    assert!(parse("## A\nX 3x8 [heavy]\n").is_err());
    assert!(parse("## A\nX 3x101\n").is_err());
}
