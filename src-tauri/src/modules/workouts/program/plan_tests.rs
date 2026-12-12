use super::*;
use crate::modules::workouts::program::current_builtin;
use crate::modules::workouts::program::text::{parse, to_text};
/// The fixed test split (`program/test_split.toml`).
fn builtin_program() -> Vec<WorkoutDay> {
    crate::modules::workouts::program::test_split()
}

fn base() -> Vec<WorkoutDay> {
    builtin_program()
}

fn run(current: &[WorkoutDay], text: &str, overrides: &[MatchOverride]) -> Plan {
    let parsed = parse(text).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    plan(current, &parsed, overrides).unwrap_or_else(|e| panic!("{e:?}"))
}

fn edited(f: impl Fn(String) -> String) -> (Vec<WorkoutDay>, String) {
    let p = base();
    let text = f(to_text(&p));
    (p, text)
}

fn kinds(p: &Plan) -> Vec<ChangeKind> {
    p.changes.iter().map(|c| c.kind).collect()
}

fn day<'a>(p: &'a [WorkoutDay], id: &str) -> &'a WorkoutDay {
    p.iter().find(|d| d.id == id).unwrap_or_else(|| panic!("day {id}"))
}

fn line_of(text: &str, starts: &str) -> u32 {
    text.lines().position(|l| l.starts_with(starts)).expect("line present") as u32 + 1
}

#[test]
fn unchanged_text_changes_nothing() {
    for p in [builtin_program(), current_builtin()] {
        let out = run(&p, &to_text(&p), &[]);
        assert_eq!(out.changes, vec![]);
        assert_eq!(out.program, p, "same keys, muscles left unset, patterns kept");
    }
}

#[test]
fn a_rename_keeps_the_key() {
    let (p, text) = edited(|t| t.replacen("Pec fly 3x12-15", "Cable fly 3x12-15", 1));
    let out = run(&p, &text, &[]);
    assert_eq!(kinds(&out), vec![ChangeKind::ExerciseRenamed]);
    assert_eq!(out.changes[0].key.as_deref(), Some("mon-pecfly"));
    assert_eq!(out.changes[0].line, Some(line_of(&text, "Cable fly")));
    let mon = day(&out.program, "mon");
    assert_eq!((mon.exercises[4].id.as_str(), mon.exercises[4].name.as_str()), ("mon-pecfly", "Cable fly"));
}

#[test]
fn sets_mode_muscle_note_and_variants() {
    let (p, text) = edited(|t| {
        t.replacen("Lat pulldown 4x8-12 (back)", "Lat pulldown 5x6-8 [bw+] (shoulders) | variants: Pull-up — slow", 1)
    });
    let out = run(&p, &text, &[]);
    use ChangeKind::*;
    assert_eq!(kinds(&out), vec![SetsRepsChanged, ModeChanged, MuscleChanged, NoteChanged, VariantsChanged]);
    assert!(out.changes.iter().all(|c| c.key.as_deref() == Some("mon-pulldown")));
    let e = &day(&out.program, "mon").exercises[1];
    assert_eq!((e.sets, e.rep_low, e.rep_high, e.mode), (5, 6, 8, LoadMode::BwPlus));
    assert_eq!((e.muscle.as_deref(), e.note.as_deref()), (Some("shoulders"), Some("slow")));
}

#[test]
fn a_line_without_sets_keeps_the_old_ones() {
    let (p, text) = edited(|t| t.replacen("Lat pulldown 4x8-12 (back)", "Lat pulldown", 1));
    let out = run(&p, &text, &[]);
    assert_eq!(out.changes, vec![]);
}

#[test]
fn remove_here_and_add_elsewhere_are_not_a_rename() {
    let (p, text) = edited(|t| t.replacen("Pec fly 3x12-15 (chest)\n", "", 1).replacen("Face pull 3x15-20", "Dips 3x8 [bw]\nFace pull 3x15-20", 1));
    let out = run(&p, &text, &[]);
    assert_eq!(kinds(&out), vec![ChangeKind::ExerciseRemoved, ChangeKind::ExerciseAdded]);
    assert_eq!(out.changes[0].key.as_deref(), Some("mon-pecfly"));
    let dips = day(&out.program, "thu").exercises.iter().find(|e| e.name == "Dips").unwrap();
    assert!(dips.id.starts_with("thu-x"), "{}", dips.id);
    assert_eq!((dips.sets, dips.rep_low, dips.mode), (3, 8, LoadMode::Bw));
}

#[test]
fn a_lift_moved_to_another_day_keeps_its_key() {
    let (p, text) = edited(|t| {
        t.replacen("Face pull 3x15-20 (rear delts)\n", "", 1).replacen("EZ-bar curl 3x8-12", "Face pull 3x15-20\nEZ-bar curl 3x8-12", 1)
    });
    let out = run(&p, &text, &[]);
    assert_eq!(kinds(&out), vec![ChangeKind::ExerciseMoved]);
    let fri = day(&out.program, "fri");
    assert_eq!(fri.exercises[3].id, "thu-facepull");
    assert!(day(&out.program, "thu").exercises.iter().all(|e| e.id != "thu-facepull"));
}

#[test]
fn reordering_a_day_reports_the_lift_that_moved() {
    let (p, text) = edited(|t| t.replacen("Cable crunch 3x10-15 (abs)\n", "", 1).replacen("Lat pulldown", "Cable crunch 3x10-15 (abs)\nLat pulldown", 1));
    let out = run(&p, &text, &[]);
    assert_eq!(kinds(&out), vec![ChangeKind::ExerciseMoved]);
    assert_eq!(out.changes[0].key.as_deref(), Some("mon-crunch"));
    let mon = day(&out.program, "mon");
    assert_eq!(mon.exercises[1].id, "mon-crunch");
    let mut ids: Vec<_> = mon.exercises.iter().map(|e| e.id.clone()).collect();
    ids.sort();
    let mut before: Vec<_> = day(&p, "mon").exercises.iter().map(|e| e.id.clone()).collect();
    before.sort();
    assert_eq!(ids, before);
}

#[test]
fn overrides_correct_a_guess() {
    let (p, text) = edited(|t| t.replacen("Pec fly 3x12-15", "Cable fly 3x12-15", 1));
    let line = line_of(&text, "Cable fly");
    let out = run(&p, &text, &[MatchOverride { line, key: None }]);
    assert_eq!(kinds(&out), vec![ChangeKind::ExerciseAdded, ChangeKind::ExerciseRemoved]);

    // link a new line on another day to the lift that was removed
    let (p, text) = edited(|t| t.replacen("Pec fly 3x12-15 (chest)\n", "", 1).replacen("Hack squat", "Dips 3x8\nHack squat", 1));
    let line = line_of(&text, "Dips");
    let out = run(&p, &text, &[MatchOverride { line, key: Some("mon-pecfly".into()) }]);
    assert!(kinds(&out).contains(&ChangeKind::ExerciseRenamed));
    assert_eq!(day(&out.program, "wed").exercises[0].id, "mon-pecfly");
}

#[test]
fn bad_overrides_are_line_errors() {
    let p = base();
    let text = to_text(&p);
    let parsed = parse(&text).unwrap();
    let errs = plan(&p, &parsed, &[MatchOverride { line: 1, key: None }]).unwrap_err();
    assert_eq!(errs[0].line, 1, "a heading is not an exercise");
    let errs = plan(&p, &parsed, &[MatchOverride { line: 2, key: Some("nope".into()) }]).unwrap_err();
    assert_eq!(errs[0].line, 2);
    let twice = [MatchOverride { line: 2, key: Some("mon-tbar".into()) }, MatchOverride { line: 3, key: Some("mon-tbar".into()) }];
    assert_eq!(plan(&p, &parsed, &twice).unwrap_err()[0].line, 3);
}

#[test]
fn day_rename_weekday_and_tag() {
    let (p, text) = edited(|t| t.replacen("## Wed: Legs A — Quads / Posterior", "## Sun: Lower A", 1));
    let out = run(&p, &text, &[]);
    use ChangeKind::*;
    assert_eq!(kinds(&out), vec![DayRenamed, DayRetagged, DayMoved]);
    let wed = day(&out.program, "wed");
    assert_eq!((wed.dow, wed.title.as_str(), wed.tag.as_str()), (0, "Lower A", ""));
    assert_eq!(wed.exercises, day(&p, "wed").exercises);
}

#[test]
fn swapping_two_days_weekdays() {
    let (p, text) = edited(|t| t.replacen("## Mon: Chest", "## Tue: Chest", 1).replacen("## Tue: Shoulders", "## Mon: Shoulders", 1));
    let out = run(&p, &text, &[]);
    assert_eq!(kinds(&out), vec![ChangeKind::DayMoved, ChangeKind::DayMoved]);
    assert_eq!((day(&out.program, "mon").dow, day(&out.program, "tue").dow), (2, 1));
}

/// A day replaced in place reads as a rename by position, and so do its
/// lines; the preview shows each guess so the owner can undo it.
#[test]
fn a_day_replaced_in_place_is_a_guessed_rename() {
    let (p, text) = edited(|t| {
        let without_sat = t.split("## Sat").next().unwrap().to_string();
        format!("{without_sat}## Arms — pump\nCurl 3x12 (biceps)\n")
    });
    let out = run(&p, &text, &[]);
    assert_eq!(out.program.len(), 6);
    let arms = out.program.last().unwrap();
    assert_eq!((arms.id.as_str(), arms.dow, arms.title.as_str()), ("sat", 6, "Arms"));
    let k = kinds(&out);
    assert_eq!(k[..3], [ChangeKind::DayRenamed, ChangeKind::DayRetagged, ChangeKind::ExerciseRenamed], "{:?}", out.changes);
    assert_eq!(out.changes[2].key.as_deref(), Some("sat-legpress"));
    let line = line_of(&text, "Curl");
    let out = run(&p, &text, &[MatchOverride { line, key: None }]);
    assert!(out.program.last().unwrap().exercises[0].id.starts_with("sat-x"));
}

#[test]
fn a_removed_day_lists_its_exercises() {
    let (p, text) = edited(|t| t.split("## Sat").next().unwrap().to_string());
    let out = run(&p, &text, &[]);
    assert_eq!(out.changes[0].kind, ChangeKind::DayRemoved);
    assert_eq!(out.changes.len(), 1 + day(&p, "sat").exercises.len());
    assert!(out.changes[1..].iter().all(|c| c.kind == ChangeKind::ExerciseRemoved && c.key.is_some()));
}

#[test]
fn a_new_day_without_a_weekday_takes_a_free_one() {
    let (p, text) = edited(|t| t.replacen("## Wed:", "## Cardio\nRow 1x20 [bw]\n\n## Wed:", 1));
    let out = run(&p, &text, &[]);
    assert_eq!(kinds(&out), vec![ChangeKind::DayAdded, ChangeKind::ExerciseAdded]);
    let cardio = out.program.iter().find(|d| d.title == "Cardio").unwrap();
    assert_eq!(cardio.dow, 0);
}

#[test]
fn a_heading_without_a_weekday_keeps_the_days_weekday() {
    let (p, text) = edited(|t| t.replacen("## Mon: Chest", "## Chest", 1));
    assert_eq!(run(&p, &text, &[]).changes, vec![]);
}
