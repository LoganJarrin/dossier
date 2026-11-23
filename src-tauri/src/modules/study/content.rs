//! Editable plan content: timeline rows (SAT calendar, applications, build
//! windows) and review resource links. These used to be code constants.

use chrono::NaiveDate;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use super::vocab::{resource_groups, RESOURCE_SECTIONS, TIMELINE_LISTS};
use super::{guards, store};
use crate::core::day;
use crate::core::error::AppResult;

#[derive(Serialize, Deserialize, Clone, Debug, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TimelineRow {
    #[serde(default)]
    pub id: i64,
    pub list: String,
    pub when_label: String,
    pub what: String,
    #[serde(default)]
    pub day: String,
    #[serde(default)]
    pub ord: i64,
    /// Days from today to `day`; negative once passed. Absent when undated.
    /// Computed on read; a value sent back is ignored.
    #[serde(default)]
    pub in_days: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ResourceLink {
    #[serde(default)]
    pub id: i64,
    pub grp: String,
    pub section: String,
    pub label: String,
    pub url: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub ord: i64,
}

pub fn timeline(c: &Connection, list: &str, today: Option<NaiveDate>) -> AppResult<Vec<TimelineRow>> {
    store::rows(
        c,
        "SELECT id, list, when_label, what, day, ord FROM study_timeline_items
         WHERE (?1 = '' OR list = ?1) ORDER BY list, ord, id",
        [list],
        |r| {
            let day: String = r.get(4)?;
            let in_days = today.zip(day::parse(&day)).map(|(t, d)| day::days_between(t, d));
            Ok(TimelineRow { id: r.get(0)?, list: r.get(1)?, when_label: r.get(2)?, what: r.get(3)?, day, ord: r.get(5)?, in_days })
        },
    )
}

pub fn resources(c: &Connection) -> AppResult<Vec<ResourceLink>> {
    store::rows(
        c,
        "SELECT id, grp, section, label, url, note, ord FROM study_resource_links ORDER BY grp, ord, id",
        [],
        |r| {
            Ok(ResourceLink {
                id: r.get(0)?,
                grp: r.get(1)?,
                section: r.get(2)?,
                label: r.get(3)?,
                url: r.get(4)?,
                note: r.get(5)?,
                ord: r.get(6)?,
            })
        },
    )
}

pub fn clean_timeline(row: &TimelineRow) -> AppResult<TimelineRow> {
    Ok(TimelineRow {
        id: row.id,
        list: guards::one_of(&row.list, &TIMELINE_LISTS, "list")?,
        when_label: guards::require_text(&row.when_label, "when", 40)?,
        what: guards::require_text(&row.what, "what", 200)?,
        day: guards::optional_day(&row.day, "date")?,
        ord: row.ord.clamp(0, 10_000),
        in_days: None,
    })
}

pub fn clean_resource(row: &ResourceLink) -> AppResult<ResourceLink> {
    Ok(ResourceLink {
        id: row.id,
        grp: guards::one_of(&row.grp, &resource_groups(), "group")?,
        section: guards::one_of(&row.section, &RESOURCE_SECTIONS, "section")?,
        label: guards::require_text(&row.label, "label", 120)?,
        url: guards::url(&row.url)?,
        note: guards::clean_text(&row.note, 200),
        ord: row.ord.clamp(0, 10_000),
    })
}

/// Insert when `id` is 0, otherwise update that row. Returns the row id.
pub fn save_timeline(c: &Connection, row: &TimelineRow) -> AppResult<i64> {
    let r = clean_timeline(row)?;
    if r.id == 0 {
        c.execute(
            "INSERT INTO study_timeline_items(list, when_label, what, day, ord) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![r.list, r.when_label, r.what, r.day, r.ord],
        )?;
        return Ok(c.last_insert_rowid());
    }
    let n = c.execute(
        "UPDATE study_timeline_items SET list = ?2, when_label = ?3, what = ?4, day = ?5, ord = ?6 WHERE id = ?1",
        params![r.id, r.list, r.when_label, r.what, r.day, r.ord],
    )?;
    store::touched(n, "that timeline row").map(|_| r.id)
}

/// Insert when `id` is 0, otherwise update that row. Returns the row id.
pub fn save_resource(c: &Connection, link: &ResourceLink) -> AppResult<i64> {
    let r = clean_resource(link)?;
    if r.id == 0 {
        c.execute(
            "INSERT INTO study_resource_links(grp, section, label, url, note, ord) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![r.grp, r.section, r.label, r.url, r.note, r.ord],
        )?;
        return Ok(c.last_insert_rowid());
    }
    let n = c.execute(
        "UPDATE study_resource_links SET grp = ?2, section = ?3, label = ?4, url = ?5, note = ?6, ord = ?7 WHERE id = ?1",
        params![r.id, r.grp, r.section, r.label, r.url, r.note, r.ord],
    )?;
    store::touched(n, "that link").map(|_| r.id)
}

pub fn delete_timeline(c: &Connection, id: i64) -> AppResult<()> {
    store::touched(c.execute("DELETE FROM study_timeline_items WHERE id = ?1", [id])?, "that row")
}

pub fn delete_resource(c: &Connection, id: i64) -> AppResult<()> {
    store::touched(c.execute("DELETE FROM study_resource_links WHERE id = ?1", [id])?, "that link")
}

#[cfg(test)]
mod tests {
    use super::super::test_conn;
    use super::*;

    #[test]
    fn timeline_counts_days_and_filters_by_list() {
        let c = test_conn();
        let sat = timeline(&c, "sat", day::parse("2026-10-06")).unwrap();
        assert_eq!(sat.len(), crate::core::personal::get().study.timeline.iter().filter(|t| t.list == "sat").count());
        assert_eq!(sat[0].in_days, Some(8));
        let build = timeline(&c, "build", None).unwrap();
        assert!(build.iter().all(|r| r.in_days.is_none()));
    }

    #[test]
    fn content_guards() {
        let bad = ResourceLink {
            id: 0,
            grp: "sat".into(),
            section: "link".into(),
            label: "x".into(),
            url: "javascript:alert(1)".into(),
            note: String::new(),
            ord: 0,
        };
        assert!(clean_resource(&bad).is_err());
        let row = TimelineRow {
            id: 0,
            list: "apps".into(),
            when_label: "Nov".into(),
            what: "Apply".into(),
            day: "2027-02-30".into(),
            ord: 0,
            in_days: None,
        };
        assert!(clean_timeline(&row).is_err());
    }
}
