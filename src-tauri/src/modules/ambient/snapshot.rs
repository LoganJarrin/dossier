//! What the ambient surfaces show: agents that need you, agents running, and
//! the next calendar event. Built from `agents::queries` (the same needs-you
//! rule as Home), `integrations::calendars::store` and the ambient settings.

use chrono::{DateTime, Duration, Utc};
use rusqlite::Connection;
use serde::Serialize;

use super::{settings, shortcut};
use crate::core::error::AppResult;
use crate::core::time::now_rfc3339;
use crate::modules::agents::model::Thread;
use crate::modules::agents::state::ThreadState;
use crate::modules::agents::queries as agents;
use crate::modules::integrations::calendars::{store as calendars, EventRow};
use crate::core::time::fmt_utc;

/// How far back an event may have started and still count as "next" (an
/// in-progress meeting is the one you want the Join link for).
const LOOKBACK_HOURS: i64 = 6;
const LOOKAHEAD_HOURS: i64 = 24;
const MAX_THREADS: i64 = 12;

#[derive(Debug, Clone, Serialize, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentBrief {
    pub thread_id: String,
    pub title: String,
    pub repo_name: String,
    pub state: ThreadState,
}

#[derive(Debug, Clone, Serialize, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct EventBrief {
    pub title: String,
    pub start_at: String,
    pub end_at: String,
    /// Best link to open: the meeting link when there is one, else the event page.
    pub link: Option<String>,
    pub meet_link: Option<String>,
}

/// What the tray and the notch show; pushed to the notch webview after every refresh.
#[derive(Debug, Clone, Serialize, Default, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "ambient://snapshot")]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub needs_you: Vec<AgentBrief>,
    pub running: Vec<AgentBrief>,
    pub next_event: Option<EventBrief>,
    pub notch_enabled: bool,
    pub shortcut: String,
    pub shortcut_pretty: String,
    pub is_mac: bool,
    /// Inside quiet hours: non-agent attention (running spinner, event countdown) is dimmed.
    pub quiet: bool,
    pub generated_at: String,
}

impl Snapshot {
    /// The tray title animates a spinner: agents are running, none needs you,
    /// and it is not quiet hours.
    pub fn spins(&self) -> bool {
        self.needs_you.is_empty() && !self.running.is_empty() && !self.quiet
    }
}

pub fn build(c: &Connection) -> AppResult<Snapshot> {
    let now = Utc::now();
    let (needs_you, running) = agent_lists(c)?;
    let from = fmt_utc(now - Duration::hours(LOOKBACK_HOURS));
    let to = fmt_utc(now + Duration::hours(LOOKAHEAD_HOURS));
    let events = calendars::visible_events(c, &from, &to)?.into_iter().map(|e| e.row);
    let shortcut = settings::capture_shortcut(c);
    Ok(Snapshot {
        needs_you,
        running,
        next_event: pick_next(events, now),
        notch_enabled: settings::notch_enabled(c),
        shortcut_pretty: shortcut::pretty(&shortcut),
        shortcut,
        is_mac: cfg!(target_os = "macos"),
        quiet: crate::core::quiet::quiet_now(c),
        generated_at: now_rfc3339(),
    })
}

fn brief(t: Thread, state: Option<ThreadState>) -> AgentBrief {
    AgentBrief { thread_id: t.id, title: t.title, repo_name: t.repo_name, state: state.unwrap_or(t.state) }
}

/// Threads waiting on the owner (shown as `needs_you`, whatever their run
/// state), then the other threads with a run queued or live.
fn agent_lists(c: &Connection) -> AppResult<(Vec<AgentBrief>, Vec<AgentBrief>)> {
    let (asking, _) = agents::needs_you(c, MAX_THREADS)?;
    let running = agents::running_threads(c, MAX_THREADS)?
        .into_iter()
        .filter(|t| t.state != ThreadState::NeedsYou && !asking.iter().any(|a| a.id == t.id))
        .map(|t| brief(t, None))
        .collect();
    let needs_you = asking.into_iter().map(|t| brief(t, Some(ThreadState::NeedsYou))).collect();
    Ok((needs_you, running))
}

/// The first timed event that has not ended yet, by start time. All-day
/// events never count: there is nothing to join and no countdown to show.
pub fn pick_next(events: impl IntoIterator<Item = EventRow>, now: DateTime<Utc>) -> Option<EventBrief> {
    let mut timed: Vec<EventRow> = events
        .into_iter()
        .filter(|e| !e.all_day)
        .filter(|e| DateTime::parse_from_rfc3339(&e.end_at).map(|d| d.with_timezone(&Utc) > now).unwrap_or(false))
        .collect();
    timed.sort_by(|a, b| a.start_at.cmp(&b.start_at));
    timed.into_iter().next().map(|e| EventBrief {
        link: e.meet_link.clone().or_else(|| e.html_link.clone()),
        title: if e.title.trim().is_empty() { "(untitled)".into() } else { e.title },
        start_at: e.start_at,
        end_at: e.end_at,
        meet_link: e.meet_link,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(title: &str, start: &str, end: &str, all_day: bool) -> EventRow {
        EventRow {
            source: crate::modules::integrations::calendars::Source::Google,
            account: "me@example.com".into(),
            calendar_id: "primary".into(),
            event_id: title.into(),
            title: title.into(),
            start_at: start.into(),
            end_at: end.into(),
            all_day,
            start_day: None,
            end_day: None,
            location: None,
            meet_link: None,
            attendees: 0,
            status: "confirmed".into(),
            html_link: Some(format!("https://calendar.example/{title}")),
            event_type: None,
            updated: None,
        }
    }

    #[test]
    fn a_thread_asking_for_help_needs_you_and_is_not_running() {
        use crate::modules::agents::testkit;
        crate::modules::test_db()
            .with(|c| {
                testkit::repo(c, "r", None)?;
                testkit::Thread { id: "asks", state: "working", ..Default::default() }.insert(c)?;
                testkit::Thread { id: "works", state: "working", ..Default::default() }.insert(c)?;
                testkit::Thread { id: "perm", state: "needs_you", ..Default::default() }.insert(c)?;
                c.execute(
                    "INSERT INTO agents_help_requests(thread_id, run_id, action, reason, details, params_json, dedupe_key, status, auto_approved, created_at)
                     VALUES ('asks', 0, 'question', 'why', '', '{}', 'k', 'pending', 0, '2026-01-01T00:00:00.000Z')",
                    [],
                )?;
                let (needs_you, running) = agent_lists(c)?;
                let mut ids: Vec<&str> = needs_you.iter().map(|b| b.thread_id.as_str()).collect();
                ids.sort();
                assert_eq!(ids, vec!["asks", "perm"]);
                assert!(needs_you.iter().all(|b| b.state == ThreadState::NeedsYou));
                assert_eq!(running.iter().map(|b| b.thread_id.as_str()).collect::<Vec<_>>(), vec!["works"]);
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn spins_only_while_agents_run_and_none_needs_you() {
        let agent = |state| AgentBrief { thread_id: "t".into(), title: "T".into(), repo_name: "r".into(), state };
        let mut snap = Snapshot::default();
        assert!(!snap.spins());
        snap.running.push(agent(ThreadState::Working));
        assert!(snap.spins());
        snap.quiet = true;
        assert!(!snap.spins());
        snap.quiet = false;
        snap.needs_you.push(agent(ThreadState::NeedsYou));
        assert!(!snap.spins());
    }

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn picks_the_earliest_unfinished_timed_event() {
        let now = at("2026-10-07T14:00:00Z");
        let events = vec![
            event("Past", "2026-10-07T09:00:00Z", "2026-10-07T10:00:00Z", false),
            event("Holiday", "2026-10-07T00:00:00Z", "2026-10-08T00:00:00Z", true),
            event("Later", "2026-10-07T16:00:00Z", "2026-10-07T17:00:00Z", false),
            event("In progress", "2026-10-07T13:30:00Z", "2026-10-07T14:30:00Z", false),
        ];
        let next = pick_next(events, now).unwrap();
        assert_eq!(next.title, "In progress");
        assert_eq!(next.link.as_deref(), Some("https://calendar.example/In progress"));
    }

    #[test]
    fn prefers_the_meeting_link() {
        let now = at("2026-10-07T14:00:00Z");
        let mut call = event("Standup", "2026-10-07T15:30:00Z", "2026-10-07T16:00:00Z", false);
        call.meet_link = Some("https://meet.example/abc".into());
        let next = pick_next(vec![call], now).unwrap();
        assert_eq!(next.title, "Standup");
        assert_eq!(next.link.as_deref(), Some("https://meet.example/abc"));
        assert!(pick_next(Vec::<EventRow>::new(), now).is_none());
    }
}
