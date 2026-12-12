//! What saving an edited routine text would change, and the program it
//! would produce. Pure; preview and apply share it, so what the owner sees is
//! what is written.
//!
//! Logged history is keyed by exercise key, so every line that is "the same
//! lift" must keep the key. Days match by title, then by an explicit weekday,
//! then by position. Exercises match by the client's overrides, then by name
//! within the matched day, then by name anywhere (a lift moved to another
//! day), then by order among what is left in the matched day (a rename). A
//! line that matches nothing is a new lift with a fresh key; an exercise that
//! nothing matches leaves this version but keeps its history in older ones.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::text::{scheme_text, weekday_name, LineError, ParsedExercise, ParsedProgram, WEEKDAYS};
use crate::modules::workouts::calc::program::muscle_of;
use crate::modules::workouts::model::{Exercise, LoadMode, WorkoutDay};
use crate::modules::workouts::names::norm_name;

/// The client's correction of a guess: link the exercise on `line` to the
/// exercise with `key`, or (`key` null) treat it as a new lift.
#[derive(Clone, Debug, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MatchOverride {
    pub line: u32,
    pub key: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    DayAdded,
    DayRemoved,
    DayRenamed,
    DayRetagged,
    /// to another weekday
    DayMoved,
    DaysReordered,
    ExerciseAdded,
    ExerciseRemoved,
    ExerciseRenamed,
    /// to another day, or another place in its day
    ExerciseMoved,
    SetsRepsChanged,
    ModeChanged,
    MuscleChanged,
    NoteChanged,
    VariantsChanged,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub kind: ChangeKind,
    /// One plain sentence.
    pub summary: String,
    /// The text line it comes from; None for what was removed.
    pub line: Option<u32>,
    /// The exercise key that keeps (or loses) its history.
    pub key: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub program: Vec<WorkoutDay>,
    pub changes: Vec<Change>,
}

/// (day index, exercise index) in the current program.
type Pos = (usize, usize);

/// For each parsed day, the matching current day.
type DayMatch = Vec<Option<usize>>;
/// For each parsed exercise, the matching current exercise.
type ExMatch = Vec<Vec<Option<Pos>>>;

pub fn plan(current: &[WorkoutDay], parsed: &ParsedProgram, overrides: &[MatchOverride]) -> Result<Plan, Vec<LineError>> {
    let days = match_days(current, parsed);
    let ex = match_exercises(current, parsed, &days, overrides)?;
    let dows = assign_dows(current, parsed, &days)?;
    let program = build(current, parsed, &days, &ex, &dows);
    let changes = describe(current, parsed, &days, &ex, &program);
    Ok(Plan { program, changes })
}

pub fn diff(current: &[WorkoutDay], parsed: &ParsedProgram) -> Result<Vec<Change>, Vec<LineError>> {
    plan(current, parsed, &[]).map(|p| p.changes)
}

fn match_days(current: &[WorkoutDay], parsed: &ParsedProgram) -> DayMatch {
    let pd = &parsed.days;
    let mut m: DayMatch = vec![None; pd.len()];
    let mut used = vec![false; current.len()];
    let mut pass = |f: &dyn Fn(usize, usize) -> bool| {
        for i in 0..pd.len() {
            if m[i].is_some() {
                continue;
            }
            if let Some(j) = (0..current.len()).find(|&j| !used[j] && f(i, j)) {
                m[i] = Some(j);
                used[j] = true;
            }
        }
    };
    pass(&|i, j| norm_name(&pd[i].title) == norm_name(&current[j].title));
    pass(&|i, j| pd[i].dow == Some(current[j].dow));
    pass(&|i, j| i == j);
    m
}

fn find_line(parsed: &ParsedProgram, line: u32) -> Option<(usize, usize)> {
    parsed.days.iter().enumerate().find_map(|(i, d)| d.exercises.iter().position(|e| e.line == line).map(|k| (i, k)))
}

fn find_key(current: &[WorkoutDay], key: &str) -> Option<Pos> {
    current.iter().enumerate().find_map(|(j, d)| d.exercises.iter().position(|e| e.id == key).map(|x| (j, x)))
}

fn apply_overrides(
    current: &[WorkoutDay],
    parsed: &ParsedProgram,
    overrides: &[MatchOverride],
    m: &mut ExMatch,
    fixed: &mut [Vec<bool>],
    used: &mut HashSet<Pos>,
) -> Result<(), Vec<LineError>> {
    let mut errors = vec![];
    let mut fail = |line: u32, msg: &str| errors.push(LineError { line, message: msg.to_string() });
    for o in overrides {
        let Some((i, k)) = find_line(parsed, o.line) else {
            fail(o.line, "This line is no longer an exercise; check the match again");
            continue;
        };
        if fixed[i][k] {
            fail(o.line, "This line has two matches; keep one");
            continue;
        }
        fixed[i][k] = true;
        let Some(key) = &o.key else { continue };
        match find_key(current, key) {
            Some(pos) if used.insert(pos) => m[i][k] = Some(pos),
            Some(_) => fail(o.line, "That exercise is already linked to another line"),
            None => fail(o.line, "That exercise is not in the current program"),
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn match_exercises(
    current: &[WorkoutDay],
    parsed: &ParsedProgram,
    days: &DayMatch,
    overrides: &[MatchOverride],
) -> Result<ExMatch, Vec<LineError>> {
    let mut m: ExMatch = parsed.days.iter().map(|d| vec![None; d.exercises.len()]).collect();
    let mut fixed: Vec<Vec<bool>> = parsed.days.iter().map(|d| vec![false; d.exercises.len()]).collect();
    let mut used: HashSet<Pos> = HashSet::new();
    apply_overrides(current, parsed, overrides, &mut m, &mut fixed, &mut used)?;
    let open = |m: &ExMatch, i: usize, k: usize| !fixed[i][k] && m[i][k].is_none();
    let same = |e: &ParsedExercise, c: &Exercise| norm_name(&e.name) == norm_name(&c.name);

    // by name within the matched day
    for (i, d) in parsed.days.iter().enumerate() {
        let Some(j) = days[i] else { continue };
        for (k, e) in d.exercises.iter().enumerate() {
            if !open(&m, i, k) {
                continue;
            }
            if let Some(x) = (0..current[j].exercises.len()).find(|&x| !used.contains(&(j, x)) && same(e, &current[j].exercises[x])) {
                m[i][k] = Some((j, x));
                used.insert((j, x));
            }
        }
    }
    // by name anywhere: a lift moved to another day
    for (i, d) in parsed.days.iter().enumerate() {
        for (k, e) in d.exercises.iter().enumerate() {
            if !open(&m, i, k) {
                continue;
            }
            let hit = current.iter().enumerate().find_map(|(j, cd)| {
                cd.exercises.iter().enumerate().find(|(x, c)| !used.contains(&(j, *x)) && same(e, *c)).map(|(x, _)| (j, x))
            });
            if let Some(pos) = hit {
                m[i][k] = Some(pos);
                used.insert(pos);
            }
        }
    }
    // by order among what is left in the matched day: a rename
    for (i, d) in parsed.days.iter().enumerate() {
        let Some(j) = days[i] else { continue };
        let left_new: Vec<usize> = (0..d.exercises.len()).filter(|&k| open(&m, i, k)).collect();
        let left_cur: Vec<usize> = (0..current[j].exercises.len()).filter(|&x| !used.contains(&(j, x))).collect();
        for (k, x) in left_new.into_iter().zip(left_cur) {
            m[i][k] = Some((j, x));
            used.insert((j, x));
        }
    }
    Ok(m)
}

/// Explicit weekdays first, then a matched day keeps its weekday if free,
/// then the first free weekday after the day before it.
fn assign_dows(current: &[WorkoutDay], parsed: &ParsedProgram, days: &DayMatch) -> Result<Vec<u32>, Vec<LineError>> {
    let mut out: Vec<Option<u32>> = parsed.days.iter().map(|d| d.dow).collect();
    for i in 0..out.len() {
        if let (None, Some(j)) = (out[i], days[i]) {
            let w = current[j].dow;
            if !out.contains(&Some(w)) {
                out[i] = Some(w);
            }
        }
    }
    let mut errors = vec![];
    for i in 0..out.len() {
        if out[i].is_some() {
            continue;
        }
        let after = if i == 0 { 0 } else { out[i - 1].unwrap_or(0) };
        match (1..=7).map(|k| (after + k) % 7).find(|w| !out.contains(&Some(*w))) {
            Some(w) => out[i] = Some(w),
            None => errors.push(LineError { line: parsed.days[i].line, message: "No weekday is free for this day".into() }),
        }
    }
    if errors.is_empty() {
        Ok(out.into_iter().map(|w| w.unwrap_or(0)).collect())
    } else {
        Err(errors)
    }
}

fn fresh(taken: &mut HashSet<String>, prefix: &str) -> String {
    loop {
        let id = format!("{prefix}{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
        if taken.insert(id.clone()) {
            return id;
        }
    }
}

/// The matched exercise with what the line says; key, pattern and a muscle
/// the line only repeats stay as they were.
fn updated(cur: &Exercise, pe: &ParsedExercise) -> Exercise {
    let (sets, rep_low, rep_high) = pe.scheme.map_or((cur.sets, cur.rep_low, cur.rep_high), |s| (s.sets, s.rep_low, s.rep_high));
    let muscle = match &pe.muscle {
        Some(m) if *m != muscle_of(cur) => Some(m.clone()),
        _ => cur.muscle.clone(),
    };
    Exercise {
        name: pe.name.clone(),
        sets,
        rep_low,
        rep_high,
        mode: pe.mode,
        muscle,
        note: pe.note.clone(),
        variants: pe.variants.clone(),
        ..cur.clone()
    }
}

fn created(id: String, pe: &ParsedExercise) -> Exercise {
    let (sets, rep_low, rep_high) = pe.scheme.map_or((3, 8, 12), |s| (s.sets, s.rep_low, s.rep_high));
    Exercise {
        id,
        name: pe.name.clone(),
        sets,
        rep_low,
        rep_high,
        mode: pe.mode,
        muscle: pe.muscle.clone(),
        pattern: None,
        note: pe.note.clone(),
        variants: pe.variants.clone(),
    }
}

fn build(current: &[WorkoutDay], parsed: &ParsedProgram, days: &DayMatch, ex: &ExMatch, dows: &[u32]) -> Vec<WorkoutDay> {
    let mut day_ids: HashSet<String> = current.iter().map(|d| d.id.clone()).collect();
    let mut ex_ids: HashSet<String> = current.iter().flat_map(|d| d.exercises.iter().map(|e| e.id.clone())).collect();
    let mut out = Vec::with_capacity(parsed.days.len());
    for (i, pd) in parsed.days.iter().enumerate() {
        let id = match days[i] {
            Some(j) => current[j].id.clone(),
            None => fresh(&mut day_ids, "day-"),
        };
        let mut exercises = Vec::with_capacity(pd.exercises.len());
        for (k, pe) in pd.exercises.iter().enumerate() {
            exercises.push(match ex[i][k] {
                Some((j, x)) => updated(&current[j].exercises[x], pe),
                None => created(fresh(&mut ex_ids, &format!("{id}-x")), pe),
            });
        }
        out.push(WorkoutDay { id, dow: dows[i], title: pd.title.clone(), tag: pd.tag.clone(), exercises });
    }
    out
}

fn label(d: &WorkoutDay) -> String {
    format!("{} {}", WEEKDAYS.get(d.dow as usize).copied().unwrap_or("?"), d.title)
}

fn mode_word(m: LoadMode) -> &'static str {
    match m {
        LoadMode::Weighted => "weighted",
        LoadMode::Bw => "bodyweight",
        LoadMode::BwPlus => "bodyweight + load",
    }
}

fn scheme_of(e: &Exercise) -> String {
    scheme_text(e.sets, e.rep_low, e.rep_high)
}

fn ch(kind: ChangeKind, summary: String, line: Option<u32>, key: Option<&str>) -> Change {
    Change { kind, summary, line, key: key.map(str::to_string) }
}

/// Indices into `seq` of one longest increasing run; the rest moved.
fn lis(seq: &[usize]) -> HashSet<usize> {
    let n = seq.len();
    let (mut len, mut prev) = (vec![1usize; n], vec![usize::MAX; n]);
    for i in 0..n {
        for j in 0..i {
            if seq[j] < seq[i] && len[j] + 1 > len[i] {
                len[i] = len[j] + 1;
                prev[i] = j;
            }
        }
    }
    let mut keep = HashSet::new();
    let mut at = (0..n).max_by_key(|&i| (len[i], std::cmp::Reverse(i)));
    while let Some(i) = at {
        keep.insert(i);
        at = (prev[i] != usize::MAX).then_some(prev[i]);
    }
    keep
}

fn describe_exercise(out: &mut Vec<Change>, old_day: &WorkoutDay, old: &Exercise, new_day: &WorkoutDay, new: &Exercise, line: u32, same_day: bool) {
    use ChangeKind::*;
    let (l, k, n) = (Some(line), Some(old.id.as_str()), new.name.as_str());
    if old.name != new.name {
        out.push(ch(ExerciseRenamed, format!("Rename {} to {n}; its history stays with it", old.name), l, k));
    }
    if !same_day {
        out.push(ch(ExerciseMoved, format!("Move {n} from {} to {}", label(old_day), label(new_day)), l, k));
    }
    if (old.sets, old.rep_low, old.rep_high) != (new.sets, new.rep_low, new.rep_high) {
        out.push(ch(SetsRepsChanged, format!("{n}: {} → {}", scheme_of(old), scheme_of(new)), l, k));
    }
    if old.mode != new.mode {
        out.push(ch(ModeChanged, format!("{n}: {} → {}", mode_word(old.mode), mode_word(new.mode)), l, k));
    }
    if muscle_of(old) != muscle_of(new) {
        out.push(ch(MuscleChanged, format!("{n}: {} → {}", muscle_of(old), muscle_of(new)), l, k));
    }
    match (&old.note, &new.note) {
        (a, b) if a == b => {}
        (None, Some(b)) => out.push(ch(NoteChanged, format!("Add a note to {n}: “{b}”"), l, k)),
        (Some(_), None) => out.push(ch(NoteChanged, format!("Remove the note on {n}"), l, k)),
        (_, b) => out.push(ch(NoteChanged, format!("Change the note on {n} to “{}”", b.as_deref().unwrap_or("")), l, k)),
    }
    if old.variants != new.variants {
        let s = if new.variants.is_empty() {
            format!("Remove the alternatives for {n}")
        } else {
            format!("Alternatives for {n}: {}", new.variants.join(", "))
        };
        out.push(ch(VariantsChanged, s, l, k));
    }
}

fn describe_day(out: &mut Vec<Change>, old: &WorkoutDay, new: &WorkoutDay, line: u32) {
    use ChangeKind::*;
    let l = Some(line);
    if old.title != new.title {
        out.push(ch(DayRenamed, format!("Rename day “{}” to “{}”", old.title, new.title), l, None));
    }
    if old.tag != new.tag {
        let s = if new.tag.is_empty() { format!("Clear the tag of {}", label(new)) } else { format!("Tag {} “{}”", label(new), new.tag) };
        out.push(ch(DayRetagged, s, l, None));
    }
    if old.dow != new.dow {
        out.push(ch(DayMoved, format!("Move {} from {} to {}", new.title, weekday_name(old.dow), weekday_name(new.dow)), l, None));
    }
}

fn removed_exercises(out: &mut Vec<Change>, j: usize, day: &WorkoutDay, used: &HashSet<Pos>) {
    for (_, e) in day.exercises.iter().enumerate().filter(|(x, _)| !used.contains(&(j, *x))) {
        out.push(ch(ChangeKind::ExerciseRemoved, format!("Remove {} from {}; its logged history stays", e.name, label(day)), None, Some(e.id.as_str())));
    }
}

fn describe(current: &[WorkoutDay], parsed: &ParsedProgram, days: &DayMatch, ex: &ExMatch, program: &[WorkoutDay]) -> Vec<Change> {
    let mut out = vec![];
    let used: HashSet<Pos> = ex.iter().flatten().flatten().copied().collect();
    for (i, pd) in parsed.days.iter().enumerate() {
        let new_day = &program[i];
        match days[i] {
            None => out.push(ch(ChangeKind::DayAdded, format!("Add day {}", label(new_day)), Some(pd.line), None)),
            Some(j) => describe_day(&mut out, &current[j], new_day, pd.line),
        }
        let mut stay: Vec<(usize, usize)> = vec![];
        for (k, pe) in pd.exercises.iter().enumerate() {
            let new = &new_day.exercises[k];
            match ex[i][k] {
                None => out.push(ch(
                    ChangeKind::ExerciseAdded,
                    format!("Add {} {} to {}", new.name, scheme_of(new), label(new_day)),
                    Some(pe.line),
                    None,
                )),
                Some((j, x)) => {
                    let same_day = days[i] == Some(j);
                    if same_day {
                        stay.push((k, x));
                    }
                    describe_exercise(&mut out, &current[j], &current[j].exercises[x], new_day, new, pe.line, same_day);
                }
            }
        }
        let keep = lis(&stay.iter().map(|(_, x)| *x).collect::<Vec<_>>());
        for (_, (k, _)) in stay.iter().enumerate().filter(|(n, _)| !keep.contains(n)) {
            let e = &new_day.exercises[*k];
            out.push(ch(
                ChangeKind::ExerciseMoved,
                format!("Move {} to place {} in {}", e.name, k + 1, label(new_day)),
                Some(pd.exercises[*k].line),
                Some(e.id.as_str()),
            ));
        }
        if let Some(j) = days[i] {
            removed_exercises(&mut out, j, &current[j], &used);
        }
    }
    for (j, d) in current.iter().enumerate().filter(|(j, _)| !days.contains(&Some(*j))) {
        out.push(ch(ChangeKind::DayRemoved, format!("Remove day {}", label(d)), None, None));
        removed_exercises(&mut out, j, d, &used);
    }
    let order: Vec<usize> = days.iter().flatten().copied().collect();
    let reordered = order.windows(2).any(|w| w[0] > w[1]);
    if reordered && !out.iter().any(|c| c.kind == ChangeKind::DayMoved) {
        out.push(ch(ChangeKind::DaysReordered, "Reorder the days in the list".into(), None, None));
    }
    out
}

#[cfg(test)]
#[path = "plan_tests.rs"]
mod tests;
