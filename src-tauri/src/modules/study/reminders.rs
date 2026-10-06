//! Optional, judgement-free reminders (setting `study.reminders`, default off):
//! a tracked assessment three days out or closer that has not been practiced, and
//! the Sunday weekly review. Each fires once. Copy states facts, never verdicts.

use std::time::Duration;

use chrono::{Datelike, NaiveDate, Timelike, Utc, Weekday};
use rusqlite::{params, Connection};
use tauri::AppHandle;

use super::plan::assessments;
use super::{settings, store};
use crate::core::day;
use crate::core::db::Db;
use crate::core::jobs;
use crate::core::error::AppResult;

const TICK: Duration = Duration::from_secs(15 * 60);
const FIRST_TICK: Duration = Duration::from_secs(60);
const LOOKAHEAD_DAYS: i64 = 3;
const SUNDAY_FROM_HOUR: u32 = 17;

pub struct Reminder {
    pub key: String,
    pub title: String,
    pub body: String,
}

fn when(in_days: i64) -> String {
    match in_days {
        0 => "today".into(),
        1 => "tomorrow".into(),
        n => format!("in {n} days"),
    }
}

/// Reminders that are due now and have not been sent yet.
pub fn due(c: &Connection, today: NaiveDate, hour: u32) -> AppResult<Vec<Reminder>> {
    let from = day::fmt(today);
    let to = day::fmt(day::shift(today, LOOKAHEAD_DAYS));
    let sent: Vec<String> = store::rows(c, "SELECT key FROM study_reminders_sent WHERE key LIKE 'assessment:%'", [], |r| r.get(0))?;
    let mut out: Vec<Reminder> = assessments::between(c, &from, &to)?
        .into_iter()
        .filter(|a| !a.practiced)
        .map(|a| (format!("assessment:{}", a.id), a))
        .filter(|(key, _)| !sent.contains(key))
        .map(|(key, a)| Reminder {
            key,
            title: format!("{}: {}", a.course, a.standard),
            body: format!(
                "This assessment is {}. A practice set before it is worth more than review after it.",
                when(day::days_between_str(&from, &a.day))
            ),
        })
        .collect();
    if today.weekday() == Weekday::Sun && hour >= SUNDAY_FROM_HOUR {
        let week = day::iso_week_key(today);
        let key = format!("review:{week}");
        let pending: bool = c.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM study_reviews WHERE week = ?1)
                AND NOT EXISTS(SELECT 1 FROM study_reminders_sent WHERE key = ?2)",
            params![week, key],
            |r| r.get(0),
        )?;
        if pending {
            out.push(Reminder {
                key,
                title: "Weekly review".into(),
                body: "Four lines when you have a minute: what worked, what didn't, one number, next week's priority.".into(),
            });
        }
    }
    Ok(out)
}

pub fn mark_sent(c: &Connection, key: &str) -> AppResult<()> {
    c.execute("INSERT OR IGNORE INTO study_reminders_sent(key) VALUES (?1)", [key])?;
    Ok(())
}

/// Spawn the interval task. Cheap when reminders are off: one settings read per tick.
pub fn spawn(app: AppHandle, db: Db) {
    let schedule = jobs::Every { first: FIRST_TICK, every: TICK, needs_network: false };
    jobs::spawn("study.reminders", schedule, move || {
        let (app, db) = (app.clone(), db.clone());
        async move { tick(&app, &db).await }
    });
}

async fn tick(app: &AppHandle, db: &Db) -> AppResult<()> {
    let pending = db
        .call(|c| {
            if !settings::reminders_enabled(c) {
                return Ok(Vec::new());
            }
            let now = Utc::now().with_timezone(&settings::effective_timezone(c));
            due(c, now.date_naive(), now.hour())
        })
        .await?;
    // Held, not dropped: unsent reminders fire on the first tick after quiet hours.
    let items: Vec<(String, String)> = pending.iter().map(|r| (r.title.clone(), r.body.clone())).collect();
    let shown = crate::core::notify::show_queued(app, crate::core::quiet::NotifyKind::Reminder, &items).await;
    for i in shown {
        let key = pending[i].key.clone();
        db.call(move |c| mark_sent(c, &key)).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::test_conn;
    use super::*;

    #[test]
    fn assessment_and_sunday_reminders_fire_once() {
        let c = test_conn();
        c.execute(
            "INSERT INTO study_assessments(course_id, day, standard) SELECT id, '2026-10-06', 'Unit 2' FROM study_courses WHERE kind = 'precalc'",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO study_assessments(course_id, day, standard, practiced) SELECT id, '2026-10-05', 'Done one', 1 FROM study_courses WHERE kind = 'physics'",
            [],
        )
        .unwrap();
        let sunday = day::parse("2026-10-04").unwrap();
        let r = due(&c, sunday, 9).unwrap();
        assert_eq!(r.len(), 1);
        assert!(r[0].body.contains("in 2 days"));
        let r = due(&c, sunday, 18).unwrap();
        assert_eq!(r.len(), 2);
        for x in &r {
            mark_sent(&c, &x.key).unwrap();
        }
        assert!(due(&c, sunday, 18).unwrap().is_empty());
    }
}
