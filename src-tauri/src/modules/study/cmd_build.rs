//! Build phases, the weekly build-log, flights; the applications checklist; and
//! the Sunday review. Their writes are `cmd_edit::ProgressOp`.

use chrono::NaiveDate;
use rusqlite::Connection;
use serde::Serialize;
use tauri::State;

use super::content::{timeline, TimelineRow};
use super::domain::REVIEW_HISTORY_WEEKS;
use super::{guards, store};
use crate::core::day;
use crate::core::error::AppResult;
use crate::core::AppState;

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Milestone {
    pub slug: String,
    pub label: String,
    pub target: String,
    pub status: i64,
    pub status_changed_at: Option<String>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Flight {
    pub id: i64,
    pub day: String,
    pub tested: String,
    pub broke: String,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BuildView {
    pub milestones: Vec<Milestone>,
    pub week: String,
    pub posted: bool,
    pub posted_weeks: Vec<String>,
    pub flights: Vec<Flight>,
    pub windows: Vec<TimelineRow>,
}

pub fn build_view(c: &Connection, today: NaiveDate) -> AppResult<BuildView> {
    let week = day::iso_week_key(today);
    let posted_weeks: Vec<String> =
        store::rows(c, "SELECT week FROM study_build_posts ORDER BY week DESC", [], |r| r.get(0))?;
    Ok(BuildView {
        milestones: store::rows(
            c,
            "SELECT slug, label, target, status, status_changed_at FROM study_milestones ORDER BY ord, slug",
            [],
            |r| {
                Ok(Milestone {
                    slug: r.get(0)?,
                    label: r.get(1)?,
                    target: r.get(2)?,
                    status: r.get(3)?,
                    status_changed_at: r.get(4)?,
                })
            },
        )?,
        posted: posted_weeks.contains(&week),
        week,
        posted_weeks,
        flights: store::rows(c, "SELECT id, day, tested, broke FROM study_flights ORDER BY day DESC, id DESC", [], |r| {
            Ok(Flight { id: r.get(0)?, day: r.get(1)?, tested: r.get(2)?, broke: r.get(3)? })
        })?,
        windows: timeline(c, "build", None)?,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn study_build(state: State<'_, AppState>, today: String) -> AppResult<BuildView> {
    let d = guards::day(&today, "today")?;
    state.db.call(move |c| build_view(c, d)).await
}

// ---------------------------------------------------------------- applications

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AppCheck {
    pub key: String,
    pub label: String,
    pub detail: String,
    pub done: bool,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AppsView {
    pub timeline: Vec<TimelineRow>,
    pub checks: Vec<AppCheck>,
}

#[tauri::command]
#[specta::specta]
pub async fn study_apps(state: State<'_, AppState>, today: String) -> AppResult<AppsView> {
    let d = guards::day(&today, "today")?;
    state
        .db
        .call(move |c| {
            Ok(AppsView {
                timeline: timeline(c, "apps", Some(d))?,
                checks: store::rows(c, "SELECT key, label, detail, done FROM study_app_checks ORDER BY ord, key", [], |r| {
                    Ok(AppCheck { key: r.get(0)?, label: r.get(1)?, detail: r.get(2)?, done: r.get(3)? })
                })?,
            })
        })
        .await
}

// ---------------------------------------------------------------- weekly review

#[derive(Serialize, Default, Clone, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub week: String,
    pub worked: String,
    pub didnt: String,
    pub number_moved: String,
    pub priority: String,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ReviewsView {
    pub week: String,
    pub current: Review,
    pub past: Vec<Review>,
}

pub fn reviews_view(c: &Connection, today: NaiveDate) -> AppResult<ReviewsView> {
    let week = day::iso_week_key(today);
    let all = store::rows(
        c,
        "SELECT week, worked, didnt, number_moved, priority FROM study_reviews ORDER BY week DESC",
        [],
        |r| Ok(Review { week: r.get(0)?, worked: r.get(1)?, didnt: r.get(2)?, number_moved: r.get(3)?, priority: r.get(4)? }),
    )?;
    let current = all.iter().find(|r| r.week == week).cloned().unwrap_or(Review { week: week.clone(), ..Default::default() });
    let past = all.into_iter().filter(|r| r.week != week).take(REVIEW_HISTORY_WEEKS).collect();
    Ok(ReviewsView { week, current, past })
}

#[tauri::command]
#[specta::specta]
pub async fn study_reviews(state: State<'_, AppState>, today: String) -> AppResult<ReviewsView> {
    let d = guards::day(&today, "today")?;
    state.db.call(move |c| reviews_view(c, d)).await
}

#[cfg(test)]
mod tests {
    use super::super::test_conn;
    use super::super::write::{self, ReviewIn};
    use super::*;

    #[test]
    fn milestones_cycle_and_stamp() {
        let c = test_conn();
        assert_eq!(write::cycle_milestone(&c, "m1").unwrap(), 1);
        assert_eq!(write::cycle_milestone(&c, "m1").unwrap(), 2);
        assert_eq!(write::cycle_milestone(&c, "m1").unwrap(), 0);
        assert!(write::cycle_milestone(&c, "nope").is_err());
        let v = build_view(&c, day::parse("2026-10-06").unwrap()).unwrap();
        assert!(v.milestones.iter().any(|m| m.slug == "m1" && m.status_changed_at.is_some()));
        assert_eq!(v.week, "2026-W41");
    }

    #[test]
    fn reviews_upsert_and_blank_delete() {
        let c = test_conn();
        let r = ReviewIn { week: "2026-W41", worked: "tutorial", didnt: "", number_moved: "", priority: "" };
        write::set_review(&c, &r).unwrap();
        write::set_review(&c, &ReviewIn { week: "2026-W40", worked: "", priority: "sleep", ..r }).unwrap();
        let v = reviews_view(&c, day::parse("2026-10-06").unwrap()).unwrap();
        assert_eq!(v.current.worked, "tutorial");
        assert_eq!(v.past.len(), 1);
        write::set_review(&c, &ReviewIn { worked: "", ..r }).unwrap();
        let v = reviews_view(&c, day::parse("2026-10-06").unwrap()).unwrap();
        assert_eq!(v.current.worked, "");
        assert_eq!(v.past.len(), 1);
    }
}
