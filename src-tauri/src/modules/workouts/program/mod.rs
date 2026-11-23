//! The training program's single way to change: `edit(today, op)`. Every
//! change (an editor op, a swap "from today on", a rotation and its undo, a
//! configured split update) forks the program in effect today into a
//! version dated today, so past versions and logged history stay as they were.

pub mod ask;
pub mod plan;
pub mod routine;
pub mod split_update;
pub mod text;

use rusqlite::Connection;
use serde::Deserialize;

use crate::core::error::{AppError, AppResult};
use crate::modules::workouts::calc::program::{effective_program, program_at};
use crate::modules::workouts::calc::rotation::{belongs, pool_by_id, rename_pattern, rotation_target};
use crate::modules::workouts::model::{Dataset, Exercise, LoadMode, PatternPool, ProgramVersion, WorkoutDay};
use crate::modules::workouts::names::{norm_name, MUSCLES};
use crate::modules::workouts::repo::{cache::load_cached, logs, program as repo, rotation};
use crate::modules::workouts::seed::{self, program::latest_program};
use crate::modules::workouts::validate::{key, text};

#[derive(Deserialize, Default, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExercisePatch {
    pub name: Option<String>,
    pub sets: Option<i64>,
    pub rep_low: Option<i64>,
    pub rep_high: Option<i64>,
    pub mode: Option<String>,
    pub muscle: Option<String>,
    /// "" clears the note
    pub note: Option<String>,
    pub variants: Option<Vec<String>>,
}

#[derive(Deserialize, specta::Type)]
#[serde(tag = "op", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum ProgramOp {
    Edit { day_id: String, ex_key: String, patch: ExercisePatch },
    /// A new exercise after `after_key` (or last), with `patch` applied in the
    /// same write. `edit_keyed` returns its key.
    Add { day_id: String, after_key: Option<String>, patch: Option<ExercisePatch> },
    Remove { day_id: String, ex_key: String },
    Move { day_id: String, ex_key: String, dir: i64 },
    /// Back to the current built-in split's version of that day.
    ResetDay { day_id: String },
    /// `dow` moves the day to that weekday; a day already there takes this
    /// day's old weekday.
    EditDay { day_id: String, title: Option<String>, tag: Option<String>, dow: Option<u32> },
    /// A new empty day on the first free weekday after `after_day_id` (or
    /// after the last day), placed after it in the list.
    AddDay { after_day_id: Option<String>, title: String, tag: String },
    /// Its exercises stay in past versions, so their history stays.
    RemoveDay { day_id: String },
    /// Swap places and weekdays with the neighbouring day.
    MoveDay { day_id: String, dir: i64 },
    /// Rename an exercise from today on, and drop the swaps that stood in for
    /// it (the day swap on `date` and any persistent swap).
    SwapFuture { day_id: String, ex_key: String, name: String, date: String },
    /// Move a stalled pattern to the next lift in its pool.
    Rotate { pattern_id: String },
    /// Put back the lift the pattern's latest rotation replaced.
    RotateUndo { pattern_id: String },
}

impl ProgramOp {
    fn check(&self) -> AppResult<()> {
        match self {
            ProgramOp::Edit { day_id, ex_key, .. }
            | ProgramOp::Remove { day_id, ex_key }
            | ProgramOp::Move { day_id, ex_key, .. } => {
                key(day_id, "Day id")?;
                key(ex_key, "Exercise key")
            }
            ProgramOp::SwapFuture { day_id, ex_key, name, date } => {
                key(day_id, "Day id")?;
                key(ex_key, "Exercise key")?;
                crate::modules::workouts::validate::day(date)?;
                text(name.trim(), 120, "An exercise name")?;
                if name.trim().is_empty() {
                    return Err(AppError::invalid("Type the replacement exercise first"));
                }
                Ok(())
            }
            ProgramOp::Add { day_id, .. }
            | ProgramOp::ResetDay { day_id }
            | ProgramOp::EditDay { day_id, .. }
            | ProgramOp::RemoveDay { day_id }
            | ProgramOp::MoveDay { day_id, .. } => key(day_id, "Day id"),
            ProgramOp::AddDay { after_day_id, .. } => after_day_id.as_deref().map_or(Ok(()), |d| key(d, "Day id")),
            ProgramOp::Rotate { pattern_id } | ProgramOp::RotateUndo { pattern_id } => key(pattern_id, "Pattern id"),
        }
    }
}

/// The split the app ships today: the latest configured split with the
/// configured split updates applied. "Reset day" goes back to this.
pub fn current_builtin() -> Vec<WorkoutDay> {
    let w = seed::config();
    split_update::updated(latest_program(w), &w.split_updates)
}

fn apply_patch(e: &mut Exercise, p: &ExercisePatch) -> AppResult<()> {
    if let Some(n) = &p.name {
        text(n, 120, "An exercise name")?;
        e.name = n.clone();
    }
    // progress clampInt: sets ≥ 1, reps ≥ 0
    if let Some(s) = p.sets {
        e.sets = s.clamp(1, 20);
    }
    if let Some(r) = p.rep_low {
        e.rep_low = r.clamp(0, 100);
    }
    if let Some(r) = p.rep_high {
        e.rep_high = r.clamp(0, 100);
    }
    if let Some(m) = &p.mode {
        e.mode = LoadMode::parse(m).ok_or_else(|| AppError::invalid("Load mode must be weighted, bw or bw_plus"))?;
    }
    if let Some(m) = &p.muscle {
        if !MUSCLES.contains(&m.as_str()) {
            return Err(AppError::invalid("Unknown muscle group"));
        }
        e.muscle = Some(m.clone());
    }
    if let Some(n) = &p.note {
        text(n, 300, "A note")?;
        e.note = Some(n.trim().to_string()).filter(|s| !s.is_empty());
    }
    if let Some(v) = &p.variants {
        if v.len() > 10 || v.iter().any(|x| x.chars().count() > 80) {
            return Err(AppError::invalid("Up to 10 alternatives of 80 characters each"));
        }
        e.variants = v.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    }
    Ok(())
}

fn find_day<'a>(p: &'a mut [WorkoutDay], id: &str) -> AppResult<&'a mut WorkoutDay> {
    p.iter_mut().find(|d| d.id == id).ok_or_else(|| AppError::not_found(format!("Program day '{id}'")))
}

fn day_title(t: &str) -> AppResult<()> {
    text(t, 80, "A day title")?;
    if t.trim().is_empty() {
        return Err(AppError::invalid("Give the day a title"));
    }
    Ok(())
}

/// The first weekday after `after` (wrapping past Saturday) that no day uses.
pub(crate) fn free_dow(p: &[WorkoutDay], after: u32) -> Option<u32> {
    (1..=7).map(|k| (after + k) % 7).find(|w| p.iter().all(|d| d.dow != *w))
}

/// A day id no day in `p` uses, that passes `validate::key`.
pub(crate) fn new_day_id(p: &[WorkoutDay]) -> String {
    loop {
        let id = format!("day-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
        if p.iter().all(|d| d.id != id) {
            return id;
        }
    }
}

fn add_day(mut p: Vec<WorkoutDay>, after: Option<&str>, title: &str, tag: &str) -> AppResult<(Vec<WorkoutDay>, String)> {
    day_title(title)?;
    text(tag, 80, "A day tag")?;
    let at = match after {
        Some(id) => p.iter().position(|d| d.id == id).ok_or_else(|| AppError::not_found(format!("Program day '{id}'")))? + 1,
        None => p.len(),
    };
    let from = if at == 0 { 0 } else { p[at - 1].dow };
    let dow = free_dow(&p, from).ok_or_else(|| AppError::invalid("Every weekday already has a day — remove or merge one first"))?;
    let id = new_day_id(&p);
    let day = WorkoutDay { id: id.clone(), dow, title: title.trim().into(), tag: tag.trim().into(), exercises: vec![] };
    p.insert(at, day);
    Ok((p, id))
}

fn set_dow(mut p: Vec<WorkoutDay>, day_id: &str, dow: u32) -> AppResult<Vec<WorkoutDay>> {
    if dow > 6 {
        return Err(AppError::invalid("Weekday must be 0 (Sunday) to 6 (Saturday)"));
    }
    let old = find_day(&mut p, day_id)?.dow;
    for d in p.iter_mut() {
        if d.id == day_id {
            d.dow = dow;
        } else if d.dow == dow {
            d.dow = old;
        }
    }
    Ok(p)
}

/// An editor op applied to a split. Pure.
fn apply_op(p: Vec<WorkoutDay>, op: &ProgramOp) -> AppResult<Vec<WorkoutDay>> {
    apply_op_keyed(p, op).map(|(p, _)| p)
}

/// `apply_op`, plus the key of the exercise an `Add` (or the day an
/// `AddDay`) created.
fn apply_op_keyed(mut p: Vec<WorkoutDay>, op: &ProgramOp) -> AppResult<(Vec<WorkoutDay>, Option<String>)> {
    let mut new_key = None;
    match op {
        ProgramOp::Edit { day_id, ex_key, patch } => {
            let d = find_day(&mut p, day_id)?;
            for e in d.exercises.iter_mut().filter(|e| &e.id == ex_key) {
                apply_patch(e, patch)?;
            }
        }
        ProgramOp::Add { day_id, after_key, patch } => {
            let d = find_day(&mut p, day_id)?;
            let id = format!("{day_id}-x{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
            let mut ex = Exercise {
                id: id.clone(),
                name: "New exercise".into(),
                sets: 3,
                rep_low: 8,
                rep_high: 12,
                mode: LoadMode::Weighted,
                muscle: None,
                pattern: None,
                note: None,
                variants: vec![],
            };
            if let Some(patch) = patch {
                apply_patch(&mut ex, patch)?;
            }
            new_key = Some(id);
            let at = after_key
                .as_ref()
                .and_then(|k| d.exercises.iter().position(|e| &e.id == k))
                .map_or(d.exercises.len(), |i| i + 1);
            d.exercises.insert(at, ex);
        }
        ProgramOp::Remove { day_id, ex_key } => {
            find_day(&mut p, day_id)?.exercises.retain(|e| &e.id != ex_key);
        }
        ProgramOp::Move { day_id, ex_key, dir } => {
            let d = find_day(&mut p, day_id)?;
            if let Some(i) = d.exercises.iter().position(|e| &e.id == ex_key) {
                let j = i as i64 + dir.signum();
                if j >= 0 && (j as usize) < d.exercises.len() {
                    d.exercises.swap(i, j as usize);
                }
            }
        }
        ProgramOp::ResetDay { day_id } => {
            let base = current_builtin()
                .into_iter()
                .find(|d| &d.id == day_id)
                .ok_or_else(|| AppError::not_found(format!("A built-in day '{day_id}'")))?;
            let d = find_day(&mut p, day_id)?;
            // A moved day stays on its weekday.
            *d = WorkoutDay { dow: d.dow, ..base };
        }
        ProgramOp::EditDay { day_id, title, tag, dow } => {
            let d = find_day(&mut p, day_id)?;
            if let Some(t) = title {
                day_title(t)?;
                d.title = t.trim().to_string();
            }
            if let Some(t) = tag {
                text(t, 80, "A day tag")?;
                d.tag = t.trim().to_string();
            }
            if let Some(w) = *dow {
                p = set_dow(p, day_id, w)?;
            }
        }
        ProgramOp::AddDay { after_day_id, title, tag } => {
            let (next, id) = add_day(p, after_day_id.as_deref(), title, tag)?;
            p = next;
            new_key = Some(id);
        }
        ProgramOp::RemoveDay { day_id } => {
            find_day(&mut p, day_id)?;
            if p.len() == 1 {
                return Err(AppError::invalid("The program needs at least one day"));
            }
            p.retain(|d| &d.id != day_id);
        }
        ProgramOp::MoveDay { day_id, dir } => {
            let i = p.iter().position(|d| &d.id == day_id).ok_or_else(|| AppError::not_found(format!("Program day '{day_id}'")))?;
            let j = i as i64 + dir.signum();
            if j >= 0 && (j as usize) < p.len() {
                let j = j as usize;
                let (a, b) = (p[i].dow, p[j].dow);
                p[i].dow = b;
                p[j].dow = a;
                p.swap(i, j);
            }
        }
        ProgramOp::SwapFuture { day_id, ex_key, name, .. } => {
            for d in p.iter_mut().filter(|d| &d.id == day_id) {
                for e in d.exercises.iter_mut().filter(|e| &e.id == ex_key) {
                    e.name = name.trim().to_string();
                }
            }
        }
        ProgramOp::Rotate { .. } | ProgramOp::RotateUndo { .. } => {
            return Err(AppError::Internal("rotation ops need the dataset".into()));
        }
    }
    Ok((p, new_key))
}

/// Apply `f` to the version dated `today`, forking the program in effect today
/// into a new version first if needed. Past versions stay frozen.
pub fn edit_today(
    c: &Connection,
    today: &str,
    f: impl FnOnce(Vec<WorkoutDay>) -> AppResult<Vec<WorkoutDay>>,
) -> AppResult<()> {
    let next = f(current_program(&repo::load_versions(c)?, today))?;
    repo::put_version(c, today, &next)
}

/// The program an edit made on `today` starts from: the version dated today,
/// else the one in effect today.
pub fn current_program(versions: &[ProgramVersion], today: &str) -> Vec<WorkoutDay> {
    match versions.iter().find(|v| v.from == today) {
        Some(v) => v.program.clone(),
        None => program_at(versions, today).to_vec(),
    }
}

/// Drop the version dated `from` when it is identical to the version before
/// it, so undoing a same-day change leaves the history exactly as it was.
pub fn drop_if_redundant(c: &Connection, from: &str) -> AppResult<bool> {
    let versions = repo::load_versions(c)?;
    let Some(i) = versions.iter().position(|v| v.from == from) else { return Ok(false) };
    if i == 0 || versions[i - 1].program != versions[i].program {
        return Ok(false);
    }
    repo::delete_version(c, from)?;
    Ok(true)
}

fn pool(data: &Dataset, pattern_id: &str) -> AppResult<PatternPool> {
    pool_by_id(&data.pools, pattern_id).cloned().ok_or_else(|| AppError::not_found("Pattern"))
}

/// The pattern's lift in the program on `day` (also when it is the last in its pool).
fn current_name(data: &Dataset, pool: &PatternPool, day: &str) -> Option<String> {
    effective_program(data, day)
        .iter()
        .find_map(|d| d.exercises.iter().find(|e| belongs(pool, e)).map(|e| e.name.clone()))
}

/// Refuses a second rotation of the same pattern on the same day, so a double
/// click can't skip a lift.
fn rotate(c: &Connection, today: &str, pattern_id: &str) -> AppResult<()> {
    if rotation::latest(c, pattern_id)?.is_some_and(|r| r.effective_from == today) {
        return Err(AppError::Conflict("Already rotated today — undo it first to pick a different lift".into()));
    }
    let data = load_cached(c)?;
    let (from_name, next) = rotation_target(&data, pattern_id, today)
        .ok_or_else(|| AppError::Conflict("Nothing to rotate to — the pool is pinned or exhausted".into()))?;
    let pool = pool(&data, pattern_id)?;
    edit_today(c, today, |p| Ok(rename_pattern(p, &pool, None, &next)))?;
    rotation::insert(c, pattern_id, &from_name, &next, today)
}

/// The lift goes back to what it was, from today forward. A rotation made
/// today is removed without a trace.
fn rotate_undo(c: &Connection, today: &str, pattern_id: &str) -> AppResult<()> {
    let last = rotation::latest(c, pattern_id)?.ok_or_else(|| AppError::Conflict("No rotation to undo".into()))?;
    let data = load_cached(c)?;
    let pool = pool(&data, pattern_id)?;
    // If the lift was changed by hand since, an undo would do nothing yet
    // still forget the rotation; refuse and keep the record.
    if current_name(&data, &pool, today).as_deref().map(norm_name) != Some(norm_name(&last.to_name)) {
        return Err(AppError::Conflict(format!(
            "This pattern is no longer {}, so there is nothing to undo. Change the lift in the program instead.",
            last.to_name
        )));
    }
    edit_today(c, today, |p| Ok(rename_pattern(p, &pool, Some(&last.to_name), &last.from_name)))?;
    drop_if_redundant(c, today)?;
    rotation::delete(c, last.id)
}

/// Change the program from `today` on, all or nothing.
pub fn edit(c: &mut Connection, today: &str, op: &ProgramOp) -> AppResult<()> {
    edit_keyed(c, today, op).map(|_| ())
}

/// `edit`, returning the new exercise's key for an `Add` or the new day's
/// id for an `AddDay` (None for other ops).
pub fn edit_keyed(c: &mut Connection, today: &str, op: &ProgramOp) -> AppResult<Option<String>> {
    crate::modules::workouts::validate::day(today)?;
    let mut new_key = None;
    op.check()?;
    let tx = c.transaction()?;
    match op {
        ProgramOp::Rotate { pattern_id } => rotate(&tx, today, pattern_id)?,
        ProgramOp::RotateUndo { pattern_id } => rotate_undo(&tx, today, pattern_id)?,
        ProgramOp::SwapFuture { ex_key, date, .. } => {
            edit_today(&tx, today, |p| apply_op(p, op))?;
            logs::put_ex_field(&tx, date, ex_key, logs::ExField::Swap, "", false)?;
            logs::put_swap(&tx, ex_key, None)?;
        }
        _ => edit_today(&tx, today, |p| {
            let (p, key) = apply_op_keyed(p, op)?;
            new_key = key;
            Ok(p)
        })?,
    }
    tx.commit()?;
    crate::modules::workouts::repo::cache::mark_changed();
    Ok(new_key)
}

/// A fixed six-day split for unit tests (`test_split.toml`), so the program
/// tests don't depend on the fixture's or anyone's real routine.
#[cfg(test)]
pub(crate) fn test_split() -> Vec<WorkoutDay> {
    let v: crate::core::personal::ProgramVersion =
        toml::from_str(include_str!("test_split.toml")).expect("program/test_split.toml is a valid program version");
    crate::modules::workouts::seed::program::days(&v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::workouts::seed::seed_if_empty;

    fn conn() -> Connection {
        let mut c = crate::modules::test_conn();
        seed_if_empty(&mut c, "2026-10-01").unwrap();
        c
    }

    fn today_program(c: &Connection, today: &str) -> Vec<WorkoutDay> {
        program_at(&repo::load_versions(c).unwrap(), today).to_vec()
    }

    #[test]
    fn reset_day_goes_back_to_the_current_split_not_the_first_one() {
        let mut c = conn();
        let today = "2026-11-02";
        let wed = |p: &[WorkoutDay]| p.iter().find(|d| d.id == "wed").cloned().unwrap();
        let first = wed(&today_program(&c, today)).exercises[0].id.clone();
        edit(&mut c, today, &ProgramOp::Remove { day_id: "wed".into(), ex_key: first }).unwrap();
        edit(&mut c, today, &ProgramOp::ResetDay { day_id: "wed".into() }).unwrap();
        let reset = wed(&today_program(&c, today));
        assert_eq!(reset, wed(&current_builtin()));
        assert!(reset.exercises.iter().any(|e| e.name == "Calf raise on leg press"));
    }

    #[test]
    fn swap_future_renames_and_clears_the_swaps() {
        let mut c = conn();
        let today = "2026-11-02";
        let mon = today_program(&c, today).into_iter().find(|d| d.id == "mon").unwrap();
        let ex = mon.exercises[0].id.clone();
        logs::put_ex_field(&c, today, &ex, logs::ExField::Swap, "Something", false).unwrap();
        let op = ProgramOp::SwapFuture { day_id: "mon".into(), ex_key: ex.clone(), name: " Cable fly ".into(), date: today.into() };
        edit(&mut c, today, &op).unwrap();
        let mon = today_program(&c, today).into_iter().find(|d| d.id == "mon").unwrap();
        assert_eq!(mon.exercises[0].name, "Cable fly");
        let swap: String = c
            .query_row("SELECT swap FROM workouts_exercise_log WHERE date = ?1 AND exercise_key = ?2", [today, ex.as_str()], |r| r.get(0))
            .unwrap();
        assert_eq!(swap, "");
        let blank = ProgramOp::SwapFuture { day_id: "mon".into(), ex_key: ex, name: "  ".into(), date: today.into() };
        assert!(edit(&mut c, today, &blank).is_err());
    }

    fn split() -> Vec<WorkoutDay> {
        super::test_split()
    }

    fn ids(p: &[WorkoutDay]) -> Vec<(&str, u32)> {
        p.iter().map(|d| (d.id.as_str(), d.dow)).collect()
    }

    #[test]
    fn add_day_takes_the_next_free_weekday_after_its_neighbour() {
        let op = ProgramOp::AddDay { after_day_id: Some("wed".into()), title: " Arms ".into(), tag: "".into() };
        let p = apply_op(split(), &op).unwrap();
        assert_eq!(p.len(), 7);
        assert_eq!(p[3].title, "Arms");
        assert_eq!(p[3].dow, 0, "Sunday is the only free weekday");
        assert!(p[3].exercises.is_empty());
        assert!(key(&p[3].id, "Day id").is_ok());
        let full = ProgramOp::AddDay { after_day_id: None, title: "More".into(), tag: "".into() };
        assert!(apply_op(p, &full).is_err(), "all seven weekdays are taken");
        let blank = ProgramOp::AddDay { after_day_id: None, title: "  ".into(), tag: "".into() };
        assert!(apply_op(split(), &blank).is_err());
    }

    #[test]
    fn add_day_at_the_end_and_after_a_gap() {
        let mut p = split();
        p.retain(|d| d.id != "wed");
        let p = apply_op(p, &ProgramOp::AddDay { after_day_id: Some("tue".into()), title: "Legs".into(), tag: "t".into() }).unwrap();
        assert_eq!((p[2].dow, p[2].tag.as_str()), (3, "t"));
        let p = apply_op(p, &ProgramOp::AddDay { after_day_id: None, title: "Cardio".into(), tag: "".into() }).unwrap();
        assert_eq!(p.last().unwrap().dow, 0);
    }

    #[test]
    fn remove_day_refuses_the_last_one() {
        let p = apply_op(split(), &ProgramOp::RemoveDay { day_id: "mon".into() }).unwrap();
        assert_eq!(p.len(), 5);
        assert!(p.iter().all(|d| d.id != "mon"));
        let one = vec![split().remove(0)];
        assert!(apply_op(one, &ProgramOp::RemoveDay { day_id: "mon".into() }).is_err());
        assert!(apply_op(split(), &ProgramOp::RemoveDay { day_id: "nope".into() }).is_err());
    }

    #[test]
    fn move_day_swaps_places_and_weekdays() {
        let p = apply_op(split(), &ProgramOp::MoveDay { day_id: "tue".into(), dir: -1 }).unwrap();
        assert_eq!(&ids(&p)[..3], &[("tue", 1), ("mon", 2), ("wed", 3)]);
        let mon_ex = &p[1].exercises[0].id;
        assert_eq!(mon_ex, "mon-incline", "exercises keep their keys");
        let edge = apply_op(split(), &ProgramOp::MoveDay { day_id: "mon".into(), dir: -1 }).unwrap();
        assert_eq!(edge, split());
    }

    #[test]
    fn edit_day_weekday_swaps_with_the_day_already_there() {
        let op = ProgramOp::EditDay { day_id: "mon".into(), title: None, tag: None, dow: Some(3) };
        let p = apply_op(split(), &op).unwrap();
        let dow = |id: &str| p.iter().find(|d| d.id == id).unwrap().dow;
        assert_eq!((dow("mon"), dow("wed")), (3, 1));
        let to_free = ProgramOp::EditDay { day_id: "mon".into(), title: None, tag: None, dow: Some(0) };
        assert_eq!(apply_op(split(), &to_free).unwrap()[0].dow, 0);
        let bad = ProgramOp::EditDay { day_id: "mon".into(), title: None, tag: None, dow: Some(7) };
        assert!(apply_op(split(), &bad).is_err());
    }

    #[test]
    fn reset_day_keeps_a_moved_day_on_its_weekday() {
        let mut c = conn();
        let today = "2026-11-02";
        edit(&mut c, today, &ProgramOp::MoveDay { day_id: "wed".into(), dir: 1 }).unwrap();
        edit(&mut c, today, &ProgramOp::ResetDay { day_id: "wed".into() }).unwrap();
        let p = today_program(&c, today);
        let wed = p.iter().find(|d| d.id == "wed").unwrap();
        assert_eq!(wed.dow, 4);
        assert_eq!(p.iter().filter(|d| d.dow == 4).count(), 1);
    }

    #[test]
    fn add_with_a_patch_is_one_write_and_returns_the_key() {
        let mut c = conn();
        let today = "2026-11-02";
        let mon = today_program(&c, today).into_iter().find(|d| d.id == "mon").unwrap();
        let after = mon.exercises[0].id.clone();
        let patch = ExercisePatch { name: Some("Dips".into()), sets: Some(4), mode: Some("bw".into()), ..Default::default() };
        let op = ProgramOp::Add { day_id: "mon".into(), after_key: Some(after), patch: Some(patch) };
        let key = edit_keyed(&mut c, today, &op).unwrap().expect("an add returns its key");
        let mon = today_program(&c, today).into_iter().find(|d| d.id == "mon").unwrap();
        let ex = &mon.exercises[1];
        assert_eq!((ex.id.as_str(), ex.name.as_str(), ex.sets, ex.mode), (key.as_str(), "Dips", 4, LoadMode::Bw));
        let bad = ExercisePatch { mode: Some("nope".into()), ..Default::default() };
        let before = repo::load_versions(&c).unwrap();
        assert!(edit_keyed(&mut c, today, &ProgramOp::Add { day_id: "mon".into(), after_key: None, patch: Some(bad) }).is_err());
        assert_eq!(repo::load_versions(&c).unwrap(), before, "a bad patch adds nothing");
        let plain = ProgramOp::Add { day_id: "mon".into(), after_key: None, patch: None };
        assert!(edit_keyed(&mut c, today, &plain).unwrap().is_some());
        let other = ProgramOp::EditDay { day_id: "mon".into(), title: Some("Push".into()), tag: None, dow: None };
        assert_eq!(edit_keyed(&mut c, today, &other).unwrap(), None);
        let add_day = ProgramOp::AddDay { after_day_id: None, title: "Cardio".into(), tag: "".into() };
        let id = edit_keyed(&mut c, today, &add_day).unwrap().expect("an added day returns its id");
        assert!(today_program(&c, today).iter().any(|d| d.id == id && d.title == "Cardio"));
    }
}
