//! One builder per brief section, each reading its source module through
//! that module's query functions.

use chrono::{Days, NaiveDate};
use rusqlite::Connection;

use super::brief::*;
use crate::core::error::AppResult;
use crate::core::time::local_midnight_utc;
use crate::modules::agents::{queries as agents, store as agents_store};
use crate::modules::integrations::accounts::store as accounts;
use crate::modules::integrations::calendars::store as calendars;
use crate::modules::integrations::digests;
use crate::modules::integrations::mail::store as mail_store;
use crate::modules::integrations::scheduler::DAILY_HOUR;
use crate::modules::study::summary as study_summary;
use crate::modules::workouts::view::summary as workouts;

/// Timed events shown at most; the calendar page has the rest.
const MAX_EVENTS: usize = 12;
const MAX_ALL_DAY: usize = 6;
const NEEDS_YOU_SHOWN: i64 = 5;
const REVIEW_SHOWN: i64 = 3;
const MAIL_ACTIONS_SHOWN: usize = 3;

// ---- calendar ----

pub fn calendar(c: &Connection, today: NaiveDate) -> AppResult<Section<CalendarBrief>> {
    if !calendars::connected(c)? {
        return Ok(Section::setup("Connect Google or Cal.com in Settings to see today's calendar."));
    }
    let tomorrow = today.checked_add_days(Days::new(1)).unwrap_or(today);
    let day = today.format("%Y-%m-%d").to_string();
    let from = local_midnight_utc(today);
    let to = local_midnight_utc(tomorrow);
    let mut all_day = Vec::new();
    let mut events = Vec::new();
    for e in calendars::visible_events(c, &from, &to)? {
        let r = &e.row;
        if r.all_day {
            // All-day rows carry local days with an exclusive end.
            let starts = r.start_day.as_deref().map_or(true, |s| s <= day.as_str());
            let ends = r.end_day.as_deref().map_or(true, |s| s > day.as_str());
            if !(starts && ends) {
                continue;
            }
        }
        let ev = BriefEvent {
            key: r.key(),
            source: r.source.as_str().to_string(),
            title: if r.title.trim().is_empty() { "(no title)".into() } else { r.title.clone() },
            start_at: r.start_at.clone(),
            end_at: r.end_at.clone(),
            all_day: r.all_day,
            location: r.location.clone().filter(|s| !s.trim().is_empty()),
            meet_link: r.meet_link.clone(),
            html_link: r.html_link.clone(),
            color: e.color.clone(),
            calendar_name: e.calendar_name.clone(),
        };
        if ev.all_day {
            all_day.push(ev);
        } else {
            events.push(ev);
        }
    }
    all_day.truncate(MAX_ALL_DAY);
    events.truncate(MAX_EVENTS);
    let data = CalendarBrief { all_day, events };
    Ok(match accounts::list_accounts(c)?.into_iter().find(|a| a.needs_reauth) {
        Some(a) => Section::ready_with_hint(Some(data), format!("Reconnect {} in Settings to keep it in sync.", a.email)),
        None => Section::ready(data),
    })
}

// ---- study ----

pub fn study(c: &Connection, today: NaiveDate) -> AppResult<Section<StudyBrief>> {
    let v = study_summary::day(c, today)?;
    let data = StudyBrief {
        label: v.label.to_string(),
        done: v.done,
        total: v.total,
        blocks: v.blocks.into_iter().map(|(key, label, done)| StudyBlock { key, label, done }).collect(),
        missed_school: v.absent,
        school_day: v.school_day,
        no_school: v.no_school,
        next_test: v.next_test.map(|t| StudyTest {
            title: t.title,
            course: t.course,
            day: t.day,
            in_days: t.in_days,
            practiced: t.practiced,
        }),
    };
    Ok(if v.calendar_known {
        Section::ready(data)
    } else {
        Section::ready_with_hint(Some(data), "Pick your school calendar in Settings to see school days.")
    })
}

// ---- training ----

pub fn training(c: &Connection, day: &str) -> AppResult<Section<TrainingBrief>> {
    let Some(v) = workouts::day(c, day)? else {
        return Ok(Section::setup("Set up your Training program in Settings."));
    };
    Ok(Section::ready(TrainingBrief {
        title: v.title,
        tag: v.tag,
        rest: v.rest,
        vacation: v.vacation,
        sets_done: v.sets_done,
        sets_total: v.sets_total,
        protein: v.protein,
        protein_target: v.protein_target,
        habits: v.habits.into_iter().map(|h| HabitBrief { name: h.name, done: h.done, skipped: h.skipped }).collect(),
    }))
}

// ---- agents ----

pub fn agents(c: &Connection) -> AppResult<Section<AgentsBrief>> {
    if !agents::has_repos(c)? {
        return Ok(Section::setup("Add a repository in Settings to run agents."));
    }
    let (threads, needs_you_count) = agents::needs_you(c, NEEDS_YOU_SHOWN)?;
    let needs_you = threads
        .into_iter()
        .map(|t| ThreadRef { thread_id: t.id, title: t.title, repo: t.repo_name })
        .collect();
    let review = agents::review_inbox(c, REVIEW_SHOWN)?
        .into_iter()
        .map(|r| {
            let title = agents_store::get_thread(c, &r.thread_id)?.title;
            Ok(ReviewRef { run_id: r.id, thread_id: r.thread_id, title, state: r.state })
        })
        .collect::<AppResult<Vec<_>>>()?;
    let runs = agents::run_counts(c)?;
    Ok(Section::ready(AgentsBrief {
        needs_you,
        needs_you_count,
        review,
        review_count: agents::review_count(c)?,
        running: runs.working,
        queued: runs.queued,
    }))
}

// ---- mail digest ----

pub fn mail(c: &Connection, day: &str) -> AppResult<Section<MailBrief>> {
    if !accounts::list_accounts(c)?.iter().any(|a| a.mail_enabled) {
        return Ok(Section::setup("Connect Google in Settings to get a morning mail digest."));
    }
    let Some(digest) = digests::mail(c, day)? else {
        return Ok(Section::ready_with_hint(None, format!("No digest yet today. One is written each morning at {DAILY_HOUR}:00.")));
    };
    // Home counts only the folders the digest covers.
    let unread_count = mail_store::digest_mail(c)?.len();
    let actions: Vec<MailLine> = digest
        .sections
        .into_iter()
        .find(|s| s.key == "action")
        .map(|s| {
            s.items
                .into_iter()
                .map(|l| MailLine { text: l.text, account: l.account, thread_id: l.thread_id, message_id: l.message_id, link: l.link })
                .collect()
        })
        .unwrap_or_default();
    Ok(Section::ready(MailBrief {
        action_count: actions.len(),
        actions: actions.into_iter().take(MAIL_ACTIONS_SHOWN).collect(),
        message_count: digest.message_count,
        unread_count,
    }))
}

// ---- AI news ----

pub fn news(c: &Connection, day: &str) -> AppResult<Section<NewsBrief>> {
    let Some(briefing) = digests::news(c, day)? else {
        return Ok(Section::ready_with_hint(None, "No AI briefing yet today."));
    };
    Ok(match briefing.items.first() {
        Some(top) => Section::ready(NewsBrief {
            headline: top.headline.clone(),
            summary: top.summary.clone(),
            url: top.sources.first().map(|s| s.url.clone()),
            story_count: briefing.items.len(),
        }),
        None => Section::ready_with_hint(None, "Today's briefing has no stories."),
    })
}
