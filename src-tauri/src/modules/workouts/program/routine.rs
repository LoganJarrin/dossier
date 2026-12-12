//! The routine text editor: the program in effect today as text, a preview
//! of what saving an edit would change, and the save, which writes one
//! version dated today (all or nothing) through `edit_today`.

use std::hash::{DefaultHasher, Hash, Hasher};

use rusqlite::Connection;
use serde::Serialize;

use super::plan::{plan, Change, MatchOverride, Plan};
use super::text::{parse, to_text, LineError, MAX_TEXT};
use super::{current_program, drop_if_redundant, edit_today};
use crate::core::error::{AppError, AppResult};
use crate::modules::workouts::model::WorkoutDay;
use crate::modules::workouts::repo::{cache::mark_changed, program as repo};
use crate::modules::workouts::validate;

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ProgramText {
    pub text: String,
    /// Pass back to `apply_text`; it changes whenever the program does.
    pub base_version_id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub changes: Vec<Change>,
    /// When there are errors, `changes` is empty.
    pub errors: Vec<LineError>,
}

/// A fingerprint of the program an edit starts from. Same-day edits rewrite
/// the version dated today, so neither its date nor its row id would do.
pub fn version_id(program: &[WorkoutDay]) -> String {
    let mut h = DefaultHasher::new();
    serde_json::to_string(program).unwrap_or_default().hash(&mut h);
    format!("{:016x}", h.finish())
}

fn check(today: &str, text: &str) -> AppResult<()> {
    validate::day(today)?;
    if text.len() > MAX_TEXT {
        return Err(AppError::invalid("The routine text is too long"));
    }
    Ok(())
}

fn planned(current: &[WorkoutDay], text: &str, overrides: &[MatchOverride]) -> Result<Plan, Vec<LineError>> {
    parse(text).and_then(|p| plan(current, &p, overrides))
}

pub fn program_text(c: &Connection, today: &str) -> AppResult<ProgramText> {
    validate::day(today)?;
    let current = current_program(&repo::load_versions(c)?, today);
    Ok(ProgramText { text: to_text(&current), base_version_id: version_id(&current) })
}

pub fn preview(c: &Connection, today: &str, text: &str, overrides: &[MatchOverride]) -> AppResult<Preview> {
    check(today, text)?;
    let current = current_program(&repo::load_versions(c)?, today);
    Ok(match planned(&current, text, overrides) {
        Ok(p) => Preview { changes: p.changes, errors: vec![] },
        Err(errors) => Preview { changes: vec![], errors },
    })
}

fn first_error(errs: &[LineError]) -> String {
    let Some(e) = errs.first() else { return "The routine text has errors".into() };
    match errs.len() {
        1 => format!("Line {}: {}", e.line, e.message),
        n => format!("Line {}: {} (and {} more)", e.line, e.message, n - 1),
    }
}

/// Save the text as the program from `today` on. Refused when the program
/// changed since `base_version_id` was read, or when any line is wrong; then
/// nothing is written. An unchanged text writes nothing either.
pub fn apply_text(c: &mut Connection, today: &str, text: &str, base_version_id: &str, overrides: &[MatchOverride]) -> AppResult<()> {
    check(today, text)?;
    let tx = c.transaction()?;
    let current = current_program(&repo::load_versions(&tx)?, today);
    if version_id(&current) != base_version_id {
        return Err(AppError::Conflict(
            "The program changed since you opened it. Copy your text, reopen the editor and paste it back to review the changes again."
                .into(),
        ));
    }
    let next = planned(&current, text, overrides).map_err(|e| AppError::invalid(first_error(&e)))?.program;
    if next == current {
        return Ok(());
    }
    edit_today(&tx, today, |_| Ok(next))?;
    drop_if_redundant(&tx, today)?;
    tx.commit()?;
    mark_changed();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::workouts::calc::program::program_at;
    use crate::modules::workouts::program::{edit, ProgramOp};
    use crate::modules::workouts::seed::seed_if_empty;

    const TODAY: &str = "2026-11-02";

    fn conn() -> Connection {
        let mut c = crate::modules::test_conn();
        seed_if_empty(&mut c, "2026-10-01").unwrap();
        c
    }

    fn now(c: &Connection) -> Vec<WorkoutDay> {
        program_at(&repo::load_versions(c).unwrap(), TODAY).to_vec()
    }

    fn renamed_first(p: &[WorkoutDay]) -> String {
        let mut q = p.to_vec();
        q[0].exercises[0].name = "Renamed lift".into();
        to_text(&q)
    }

    #[test]
    fn apply_renames_in_a_new_version_and_keeps_the_key() {
        let mut c = conn();
        let before = repo::load_versions(&c).unwrap();
        let old = now(&c);
        let key = old[0].exercises[0].id.clone();
        let t = program_text(&c, TODAY).unwrap();
        assert_eq!(t.text, to_text(&old));
        let text = renamed_first(&old);
        let pv = preview(&c, TODAY, &text, &[]).unwrap();
        assert_eq!(pv.errors, vec![]);
        assert_eq!(pv.changes.len(), 1);
        assert_eq!(pv.changes[0].key.as_deref(), Some(key.as_str()));
        apply_text(&mut c, TODAY, &text, &t.base_version_id, &[]).unwrap();
        let after = repo::load_versions(&c).unwrap();
        let new = now(&c);
        assert_eq!((new[0].exercises[0].id.as_str(), new[0].exercises[0].name.as_str()), (key.as_str(), "Renamed lift"));
        assert_eq!(after.last().unwrap().from, TODAY);
        for v in &before {
            assert_eq!(after.iter().find(|a| a.from == v.from).map(|a| &a.program), Some(&v.program), "past versions stay as they were");
        }
        assert_ne!(program_text(&c, TODAY).unwrap().base_version_id, t.base_version_id);
    }

    #[test]
    fn a_stale_base_is_refused_and_writes_nothing() {
        let mut c = conn();
        let t = program_text(&c, TODAY).unwrap();
        let day = now(&c)[0].id.clone();
        edit(&mut c, TODAY, &ProgramOp::EditDay { day_id: day, title: Some("Other".into()), tag: None, dow: None }).unwrap();
        let mid = repo::load_versions(&c).unwrap();
        let text = renamed_first(&now(&c));
        let err = apply_text(&mut c, TODAY, &text, &t.base_version_id, &[]).unwrap_err();
        assert!(matches!(err, AppError::Conflict(ref m) if m.contains("changed since you opened it")), "{err}");
        assert_eq!(repo::load_versions(&c).unwrap(), mid);
    }

    #[test]
    fn a_bad_line_writes_nothing() {
        let mut c = conn();
        let t = program_text(&c, TODAY).unwrap();
        let before = repo::load_versions(&c).unwrap();
        let text = format!("{}Curl 3x8 (upper chest)\n", t.text);
        let pv = preview(&c, TODAY, &text, &[]).unwrap();
        assert_eq!((pv.changes.len(), pv.errors.len()), (0, 1));
        let err = apply_text(&mut c, TODAY, &text, &t.base_version_id, &[]).unwrap_err();
        assert!(err.to_string().starts_with("Line "), "{err}");
        assert_eq!(repo::load_versions(&c).unwrap(), before);
    }

    #[test]
    fn unchanged_text_writes_no_version() {
        let mut c = conn();
        let t = program_text(&c, TODAY).unwrap();
        let before = repo::load_versions(&c).unwrap();
        apply_text(&mut c, TODAY, &t.text, &t.base_version_id, &[]).unwrap();
        assert_eq!(repo::load_versions(&c).unwrap(), before);
    }

    #[test]
    fn editing_back_to_the_previous_version_drops_todays() {
        let mut c = conn();
        let before = repo::load_versions(&c).unwrap();
        let t = program_text(&c, TODAY).unwrap();
        let text = renamed_first(&now(&c));
        apply_text(&mut c, TODAY, &text, &t.base_version_id, &[]).unwrap();
        let t2 = program_text(&c, TODAY).unwrap();
        apply_text(&mut c, TODAY, &t.text, &t2.base_version_id, &[]).unwrap();
        assert_eq!(repo::load_versions(&c).unwrap(), before);
    }
}
