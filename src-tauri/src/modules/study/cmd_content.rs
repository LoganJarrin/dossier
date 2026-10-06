//! The editable plan content, read (see `content.rs`); its writes are
//! `cmd_edit::ContentOp`. Also the plan's fixed prose and targets from the
//! personal config.

use serde::Serialize;
use tauri::State;

use super::content::{self, ResourceLink, TimelineRow};
use super::guards;
use crate::core::error::AppResult;
use crate::core::personal;
use crate::core::AppState;

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ContentView {
    pub timeline: Vec<TimelineRow>,
    pub resources: Vec<ResourceLink>,
}

#[tauri::command]
#[specta::specta]
pub async fn study_content(state: State<'_, AppState>, today: String) -> AppResult<ContentView> {
    let d = guards::day(&today, "today")?;
    state.db.call(move |c| Ok(ContentView { timeline: content::timeline(c, "", Some(d))?, resources: content::resources(c)? })).await
}

/// A page's property row: tags (with a tone), then text.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PageRowView {
    pub label: String,
    pub tags: Vec<String>,
    /// "accent", "outline" or none.
    pub tone: Option<String>,
    pub text: String,
}

/// A study page's optional texts; generic ones stand in for what is absent.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PageView {
    pub description: Option<String>,
    pub rows: Vec<PageRowView>,
    pub callout: Option<String>,
    pub hint: Option<String>,
    pub empty: Option<String>,
    /// Resources only: the link groups in order.
    pub groups: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PlanPageView {
    pub description: Option<String>,
    pub rows: Vec<PageRowView>,
    /// `(section heading, title shown)`.
    pub section_titles: Vec<(String, String)>,
    /// `(section heading, callout above its text)`.
    pub section_callouts: Vec<(String, String)>,
    pub tracker_after: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PagesView {
    pub plan: PlanPageView,
    pub sat: PageView,
    pub courses: PageView,
    pub apps: PageView,
    pub build: PageView,
    pub resources: PageView,
}

/// What the Courses page shows under a course of this kind.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CourseExtras {
    pub kind: String,
    pub name: String,
    pub albert: bool,
    pub weekly_sheet: bool,
    /// The course's line label in a tutor-session summary ("CALC").
    pub tutor_section: Option<String>,
    pub hint: Option<String>,
    pub callout: Option<String>,
}

/// The plan text the study pages render, from `[study]` in the personal config.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PlanText {
    /// `## ` sections, with `{{timeline:<list>}}` lines where a timeline goes.
    pub markdown: String,
    pub sat_score_target: Option<i64>,
    pub sat_question_target: i64,
    pub pages: PagesView,
    pub courses: Vec<CourseExtras>,
}

fn rows(rows: &[personal::PageRow]) -> Vec<PageRowView> {
    rows.iter().map(|r| PageRowView { label: r.label.clone(), tags: r.tags.clone(), tone: r.tone.clone(), text: r.text.clone() }).collect()
}

fn page(p: &personal::Page) -> PageView {
    PageView {
        description: p.description.clone(),
        rows: rows(&p.rows),
        callout: p.callout.clone(),
        hint: p.hint.clone(),
        empty: p.empty.clone(),
        groups: p.groups.clone(),
    }
}

fn pairs(m: &std::collections::BTreeMap<String, String>) -> Vec<(String, String)> {
    m.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

pub fn plan_text(s: &personal::Study) -> PlanText {
    let pg = &s.pages;
    PlanText {
        markdown: s.plan_markdown.clone(),
        sat_score_target: s.sat.score_target,
        sat_question_target: s.sat.question_target,
        pages: PagesView {
            plan: PlanPageView {
                description: pg.plan.description.clone(),
                rows: rows(&pg.plan.rows),
                section_titles: pairs(&pg.plan.section_titles),
                section_callouts: pairs(&pg.plan.section_callouts),
                tracker_after: pg.plan.tracker_after.clone(),
            },
            sat: page(&pg.sat),
            courses: page(&pg.courses),
            apps: page(&pg.apps),
            build: page(&pg.build),
            resources: page(&pg.resources),
        },
        courses: s
            .courses
            .iter()
            .map(|c| CourseExtras { kind: c.kind.clone(), name: c.name.clone(), albert: c.albert, weekly_sheet: c.weekly_sheet, tutor_section: c.tutor_section.clone(), hint: c.hint.clone(), callout: c.callout.clone() })
            .collect(),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn study_plan() -> AppResult<PlanText> {
    Ok(plan_text(&personal::get().study))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plan_text_is_the_config_s() {
        let s = &personal::get().study;
        let p = plan_text(s);
        assert!(p.markdown.contains("## ") && p.markdown == s.plan_markdown);
        assert_eq!((p.sat_score_target, p.sat_question_target), (s.sat.score_target, s.sat.question_target));
        assert_eq!(p.courses.len(), s.courses.len());
        assert_eq!(p.courses.iter().filter(|c| c.albert).count(), 1, "the example has one practice-set course");
    }
}
