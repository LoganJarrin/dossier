//! Replace study data with a [`Dataset`], validating every record on the way in.
//! Invalid records are skipped and counted rather than failing the whole import.

use std::collections::{BTreeMap, HashMap};

use rusqlite::{params, Transaction};
use serde::Serialize;

use super::content::{self, ResourceLink, TimelineRow};
use super::dataset::Dataset;
use super::domain::{SECTION_SCORE_MAX, SECTION_SCORE_MIN};
use super::plan::sat;
use super::vocab::SatSection;
use super::write::{self, AssessmentIn, CourseIn, EntryIn, ReviewIn, SatErrorIn};
use super::{guards, seed, store};
use crate::core::day;
use crate::core::error::{AppError, AppResult};

#[derive(Serialize, Default, Debug, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub imported: BTreeMap<&'static str, usize>,
    pub skipped: usize,
}

impl ImportReport {
    fn add(&mut self, table: &'static str) {
        *self.imported.entry(table).or_default() += 1;
    }

    /// Count a record written through `write`: one that fails validation is
    /// skipped; any other error fails the import.
    fn record<T>(&mut self, table: &'static str, result: AppResult<T>) -> AppResult<()> {
        match result {
            Ok(_) => self.add(table),
            Err(AppError::Invalid(_) | AppError::NotFound(_)) => self.skipped += 1,
            Err(e) => return Err(e),
        }
        Ok(())
    }
}

const CLEARED: [&str; 13] = [
    // Replaced by the dataset's own sessions, which match its other tables.
    "DELETE FROM study_tutor_sessions",
    "DELETE FROM study_days",
    "DELETE FROM study_calendar_events",
    "DELETE FROM study_sat_count_log",
    "DELETE FROM study_sat_errors",
    "DELETE FROM study_bluebook_tests",
    "DELETE FROM study_courses",
    "DELETE FROM study_albert_sets",
    "DELETE FROM study_physics_sheets",
    "DELETE FROM study_build_posts",
    "DELETE FROM study_flights",
    "DELETE FROM study_reviews",
    "DELETE FROM study_reminders_sent",
];

const RESET: [&str; 2] = [
    "UPDATE study_milestones SET status = 0, status_changed_at = NULL",
    "UPDATE study_app_checks SET done = 0, done_at = NULL",
];

fn day(s: &str) -> Option<String> {
    day::parse(s).map(day::fmt)
}

/// Replace everything with `ds`. `today` dates the baseline volume row when the
/// source has totals but no per-day log.
pub fn write(tx: &Transaction, ds: &Dataset, today: &str) -> AppResult<ImportReport> {
    let mut rep = ImportReport::default();
    for sql in CLEARED.iter().chain(RESET.iter()) {
        tx.execute(sql, [])?;
    }
    write_days(tx, ds, &mut rep)?;
    write_sat(tx, ds, today, &mut rep)?;
    write_courses(tx, ds, &mut rep)?;
    write_build(tx, ds, &mut rep)?;
    write_content(tx, ds, &mut rep)?;
    write_tutor_sessions(tx, ds, &mut rep)?;
    let no_courses: bool = tx.query_row("SELECT NOT EXISTS(SELECT 1 FROM study_courses)", [], |r| r.get(0))?;
    seed::sync(tx, no_courses)?;
    Ok(rep)
}

fn write_days(tx: &Transaction, ds: &Dataset, rep: &mut ImportReport) -> AppResult<()> {
    for d in &ds.days {
        let Some(key) = day(&d.day) else { rep.skipped += 1; continue };
        tx.execute(
            "INSERT OR REPLACE INTO study_days(day, broke, absent) VALUES (?1, ?2, ?3)",
            params![key, guards::clean_text(&d.broke, write::DAY_NOTE_MAX), d.absent],
        )?;
        for (block, done) in &d.blocks {
            let block = guards::clean_text(block, write::BLOCK_KEY_MAX);
            if !block.is_empty() {
                tx.execute(
                    "INSERT OR REPLACE INTO study_day_blocks(day, block_key, done) VALUES (?1, ?2, ?3)",
                    params![key, block, done],
                )?;
            }
        }
        store::prune_day(tx, &key)?;
        rep.add("days");
    }
    for e in &ds.calendar_events {
        let entry = EntryIn {
            day: e.day.clone(),
            start: e.start.clone(),
            end: e.end.clone(),
            title: e.title.clone(),
            kind: if e.kind == "test" { "test" } else { "event" }.to_string(),
            class_name: e.class_name.clone(),
        };
        rep.record("calendarEvents", write::add_calendar_event(tx, &entry))?;
    }
    Ok(())
}

fn write_sat(tx: &Transaction, ds: &Dataset, today: &str, rep: &mut ImportReport) -> AppResult<()> {
    let counts = [(SatSection::Math, ds.sat_counts.math.max(0)), (SatSection::Rw, ds.sat_counts.rw.max(0))];
    let mut logged: HashMap<SatSection, i64> = HashMap::new();
    for l in &ds.sat_count_log {
        let (Some(d), Ok(section)) = (day(&l.day), l.section.parse::<SatSection>()) else { rep.skipped += 1; continue };
        let kind = if l.kind == "baseline" { "baseline" } else { "bump" };
        let delta = l.delta.clamp(-1000, 100_000);
        tx.execute(
            "INSERT INTO study_sat_count_log(day, section, delta, kind) VALUES (?1, ?2, ?3, ?4)",
            params![d, section, delta, kind],
        )?;
        *logged.entry(section).or_default() += delta;
    }
    for (section, n) in counts {
        sat::add_baseline(tx, today, section, n - logged.get(&section).copied().unwrap_or(0))?;
    }
    for e in &ds.sat_errors {
        let miss = SatErrorIn { day: &e.day, domain: &e.domain, cause: &e.cause, note: &e.note, resolved: e.resolved };
        rep.record("satErrors", write::add_sat_error(tx, &miss))?;
    }
    // An out-of-range section score is dropped rather than losing the whole test.
    let score = |v: Option<i64>| v.filter(|s| (SECTION_SCORE_MIN..=SECTION_SCORE_MAX).contains(s)).map(|s| s as f64);
    for b in &ds.bluebook {
        rep.record("bluebookTests", write::add_bluebook(tx, &b.day, score(b.rw), score(b.math), &b.notes))?;
    }
    Ok(())
}

fn write_courses(tx: &Transaction, ds: &Dataset, rep: &mut ImportReport) -> AppResult<()> {
    let mut ids: HashMap<&str, i64> = HashMap::new();
    for (i, c) in ds.courses.iter().enumerate() {
        let deadline = guards::optional_day(&c.reassess_deadline, "").unwrap_or_default();
        let course = CourseIn {
            name: &c.name,
            kind: c.kind.as_deref(),
            reassess_deadline: &deadline,
            ord: Some(if c.ord != 0 { c.ord } else { i as i64 }),
            archived: c.archived,
        };
        let added = write::add_course(tx, &course);
        if let Ok(id) = &added {
            ids.insert(c.key.as_str(), *id);
        }
        rep.record("courses", added)?;
    }
    for a in &ds.assessments {
        let Some(course_id) = ids.get(a.course_key.as_str()).copied() else { rep.skipped += 1; continue };
        let rec = AssessmentIn {
            course_id,
            day: &a.day,
            standard: &a.standard,
            score: &a.score,
            first_score: &a.first_score,
            reassessed: a.reassessed,
            practiced: a.practiced,
        };
        rep.record("assessments", write::add_assessment(tx, &rec))?;
    }
    for (i, a) in ds.albert_sets.iter().enumerate() {
        let ord = Some(if a.ord != 0 { a.ord } else { i as i64 });
        rep.record("albertSets", write::add_albert(tx, &a.unit, ord, a.before, a.after))?;
    }
    for s in &ds.physics_sheets {
        if guards::week_key(&s.week, "").is_err() || guards::is_blank_sheet(s.done, &guards::clean_text(&s.miss_topics, write::SHEET_TOPICS_MAX)) {
            rep.skipped += 1;
            continue;
        }
        rep.record("physicsSheets", write::set_sheet(tx, &s.week, s.done, &s.miss_topics))?;
    }
    Ok(())
}

fn write_build(tx: &Transaction, ds: &Dataset, rep: &mut ImportReport) -> AppResult<()> {
    for m in &ds.milestones {
        let slug = guards::clean_text(&m.slug, 32);
        let label = Some(guards::clean_text(&m.label, 120)).filter(|l| !l.is_empty()).unwrap_or_else(|| slug.clone());
        if slug.is_empty() {
            rep.skipped += 1;
            continue;
        }
        tx.execute(
            // A started or finished milestone always has a change time.
            "INSERT INTO study_milestones(slug, label, target, status, ord, status_changed_at)
             VALUES (?1, ?2, ?3, ?4, 99, CASE WHEN ?4 > 0 THEN COALESCE(?5, strftime('%Y-%m-%dT%H:%M:%fZ','now')) END)
             ON CONFLICT(slug) DO UPDATE SET status = excluded.status, status_changed_at = excluded.status_changed_at",
            params![slug, label, guards::clean_text(&m.target, 60), m.status.clamp(0, 2), m.status_changed_at],
        )?;
        rep.add("milestones");
    }
    for w in &ds.build_posts {
        if guards::week_key(w, "").is_err() {
            rep.skipped += 1;
            continue;
        }
        tx.execute("INSERT OR IGNORE INTO study_build_posts(week) VALUES (?1)", [w])?;
        rep.add("buildPosts");
    }
    for f in &ds.flights {
        rep.record("flights", write::add_flight(tx, &f.day, &f.tested, &f.broke))?;
    }
    for key in &ds.app_checks {
        let key = guards::clean_text(key, 32);
        if key.is_empty() {
            continue;
        }
        tx.execute(
            // Done always comes with a time, as when ticked in the app.
            "INSERT INTO study_app_checks(key, label, ord, done, done_at) VALUES (?1, ?1, 99, 1, strftime('%Y-%m-%dT%H:%M:%fZ','now'))
             ON CONFLICT(key) DO UPDATE SET done = 1, done_at = COALESCE(done_at, excluded.done_at)",
            [&key],
        )?;
        rep.add("appChecks");
    }
    for r in &ds.reviews {
        let fields = [&r.worked, &r.didnt, &r.number_moved, &r.priority].map(|f| guards::clean_text(f, write::REVIEW_FIELD_MAX));
        if guards::week_key(&r.week, "").is_err() || guards::is_blank_review(&fields.each_ref().map(|s| s.as_str())) {
            rep.skipped += 1;
            continue;
        }
        let review = ReviewIn { week: &r.week, worked: &r.worked, didnt: &r.didnt, number_moved: &r.number_moved, priority: &r.priority };
        rep.record("reviews", write::set_review(tx, &review))?;
    }
    Ok(())
}

fn write_content(tx: &Transaction, ds: &Dataset, rep: &mut ImportReport) -> AppResult<()> {
    if let Some(items) = &ds.timeline {
        tx.execute("DELETE FROM study_timeline_items", [])?;
        for row in items {
            rep.record("timeline", content::save_timeline(tx, &TimelineRow { id: 0, ..row.clone() }))?;
        }
    }
    if let Some(links) = &ds.resources {
        tx.execute("DELETE FROM study_resource_links", [])?;
        for link in links {
            rep.record("resources", content::save_resource(tx, &ResourceLink { id: 0, ..link.clone() }))?;
        }
    }
    if let Some(cal) = &ds.imported_calendar {
        let events: Vec<_> = cal.events.iter().filter_map(store::clean_event).collect();
        rep.skipped += cal.events.len() - events.len();
        let source = if cal.source == "ics" || cal.source == "calendar-json" { cal.source.as_str() } else { "dossier" };
        let on = day(&cal.imported_on).unwrap_or_default();
        store::write_batch(tx, source, &guards::clean_text(&cal.file_name, 200), &on, &guards::clean_text(&cal.timezone, 64), &events)?;
        *rep.imported.entry("calendar").or_default() += events.len();
    }
    Ok(())
}

/// Sessions come back as they were, so a re-paste of one stays refused.
fn write_tutor_sessions(tx: &Transaction, ds: &Dataset, rep: &mut ImportReport) -> AppResult<()> {
    for t in &ds.tutor_sessions {
        let Some(d) = day(&t.day).filter(|_| !t.raw.trim().is_empty()) else { rep.skipped += 1; continue };
        let created = Some(t.created_at.as_str()).filter(|s| !s.is_empty());
        tx.execute(
            "INSERT INTO study_tutor_sessions(day, subject, raw, parsed_json, hidden, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, COALESCE(?6, strftime('%Y-%m-%dT%H:%M:%fZ','now')))",
            params![d, t.subject, t.raw, t.parsed_json, t.hidden, created],
        )?;
        rep.add("tutorSessions");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{dataset, test_conn, write as w};
    use super::*;

    #[test]
    fn an_export_round_trips_first_scores_and_tutor_sessions() {
        let mut c = test_conn();
        let p: i64 = c.query_row("SELECT id FROM study_courses WHERE kind = 'physics'", [], |r| r.get(0)).unwrap();
        let id = w::add_assessment(&c, &w::AssessmentIn::new(p, "2026-09-01", "std", "2")).unwrap();
        w::set_assessment_flags(&c, id, Some(true), None).unwrap();
        w::set_score(&c, id, "3.5").unwrap();
        c.execute(
            "INSERT INTO study_tutor_sessions(day, subject, raw, parsed_json, hidden) VALUES ('2026-10-13', 'Physics', 'SAT: math 1', '{}', 1)",
            [],
        )
        .unwrap();
        let json = serde_json::to_string(&dataset::read(&c).unwrap()).unwrap();
        let back: Dataset = serde_json::from_str(&json).unwrap();
        assert_eq!(back.version, dataset::VERSION);

        let tx = c.transaction().unwrap();
        write(&tx, &back, "2026-10-13").unwrap();
        tx.commit().unwrap();
        let first: (String, f64) = c
            .query_row("SELECT first_score_text, first_score_num FROM study_assessments", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(first, ("2".to_string(), 2.0));
        let (raw, hidden): (String, bool) =
            c.query_row("SELECT raw, hidden FROM study_tutor_sessions", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((raw.as_str(), hidden), ("SAT: math 1", true));
    }

    #[test]
    fn a_version_1_file_still_imports() {
        let mut c = test_conn();
        let v1 = r#"{"format":"dossier.study","version":1,"assessments":[],"satCounts":{"math":5,"rw":0}}"#;
        let ds: Dataset = serde_json::from_str(v1).unwrap();
        let tx = c.transaction().unwrap();
        write(&tx, &ds, "2026-10-13").unwrap();
        tx.commit().unwrap();
        assert_eq!(sat::counts(&c).unwrap().math, 5);
    }
}
