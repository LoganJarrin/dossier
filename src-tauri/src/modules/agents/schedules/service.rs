//! Create, edit, enable and delete scheduled prompts. Every change works out
//! the next due time from now and wakes the engine so it sleeps until the
//! new earliest one.

use chrono::Utc;

use super::model::{ScheduleInput, ScheduleView, Target};
use super::spec::next_after;
use super::{engine, store};
use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::core::time::fmt_utc;
use crate::modules::agents::inbox::{self, Kind};
use crate::modules::agents::state::PERMISSION_MODES;
use crate::modules::agents::threads::{check_effort, check_prompt};

pub const MAX_NAME_CHARS: usize = 80;

/// The input checked and tidied (name trimmed, effort normalised).
pub fn validate(input: ScheduleInput) -> AppResult<ScheduleInput> {
    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::invalid("give the scheduled prompt a name"));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(AppError::invalid(format!("the name is too long ({MAX_NAME_CHARS} characters max)")));
    }
    check_prompt(&input.prompt)?;
    input.spec.validate()?;
    if !PERMISSION_MODES.contains(&input.permission_mode.as_str()) {
        return Err(AppError::invalid(format!("permission mode must be one of {}", PERMISSION_MODES.join(", "))));
    }
    let effort = check_effort(input.effort.as_deref())?;
    Ok(ScheduleInput { name, effort, ..input })
}

fn next_from_now(enabled: bool, spec: super::spec::ScheduleSpec) -> Option<String> {
    let now = Utc::now();
    enabled.then(|| fmt_utc(next_after(spec, engine::local_tz(), now, now)))
}

pub async fn list(db: &Db) -> AppResult<Vec<ScheduleView>> {
    db.call(|c| store::list(c)).await
}

pub async fn save(db: &Db, input: ScheduleInput) -> AppResult<ScheduleView> {
    let input = validate(input)?;
    let next = next_from_now(input.enabled, input.spec);
    let view = db
        .call(move |c| {
            crate::modules::agents::store::get_repo(c, input.repo_id)?;
            if let Some(id) = input.id {
                let old = store::get(c, id)?.view;
                // The old continuing thread stops being this schedule's.
                if old.target == Target::Continue && (input.target != Target::Continue || old.repo_id != input.repo_id) {
                    inbox::forget(c, Kind::Schedule, id)?;
                }
            }
            let id = store::save(c, &input, next.as_deref())?;
            Ok(store::get(c, id)?.view)
        })
        .await?;
    engine::poke();
    Ok(view)
}

pub async fn set_enabled(db: &Db, id: i64, enabled: bool) -> AppResult<ScheduleView> {
    let view = db
        .call(move |c| {
            let spec = store::get(c, id)?.view.spec;
            store::set_enabled(c, id, enabled, next_from_now(enabled, spec).as_deref())?;
            Ok(store::get(c, id)?.view)
        })
        .await?;
    engine::poke();
    Ok(view)
}

/// The schedule goes; its threads stay in Agents (no longer standing).
pub async fn delete(db: &Db, id: i64) -> AppResult<()> {
    db.call(move |c| {
        inbox::forget(c, Kind::Schedule, id)?;
        store::delete(c, id)
    })
    .await?;
    engine::poke();
    Ok(())
}
