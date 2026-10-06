//! Google Calendar v3: calendar list + expanded events (singleEvents=true).

use chrono::NaiveDate;
use reqwest::Url;
use serde::Deserialize;

use crate::core::error::{AppError, AppResult};
use crate::modules::integrations::calendars::{CalendarMeta, EventRow, Source};
use crate::core::text::truncate_chars;
use crate::core::time::{local_midnight_utc, normalise_instant};
use crate::core::http;

const BASE: &str = "https://www.googleapis.com/calendar/v3/";
const MAX_PAGES: usize = 10;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListResp<T> {
    #[serde(default = "Vec::new")]
    items: Vec<T>,
    #[serde(default)]
    next_page_token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CalendarEntry {
    id: String,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    summary_override: Option<String>,
    #[serde(default)]
    background_color: Option<String>,
    #[serde(default)]
    primary: bool,
    #[serde(default)]
    selected: bool,
    #[serde(default)]
    deleted: bool,
}

pub fn parse_calendar_list(body: &str) -> AppResult<(Vec<CalendarMeta>, Option<String>)> {
    let r: ListResp<CalendarEntry> = serde_json::from_str(body)?;
    let cals = r
        .items
        .into_iter()
        .filter(|c| !c.deleted)
        .map(|c| CalendarMeta {
            name: c.summary_override.or(c.summary).unwrap_or_else(|| c.id.clone()),
            id: c.id,
            color: c.background_color,
            primary: c.primary,
            selected: c.selected || c.primary,
        })
        .collect();
    Ok((cals, r.next_page_token))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct GTime {
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    date_time: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EntryPoint {
    #[serde(default)]
    entry_point_type: Option<String>,
    #[serde(default)]
    uri: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConferenceData {
    #[serde(default)]
    entry_points: Vec<EntryPoint>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GEvent {
    id: String,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    start: Option<GTime>,
    #[serde(default)]
    end: Option<GTime>,
    #[serde(default)]
    location: Option<String>,
    #[serde(default)]
    hangout_link: Option<String>,
    #[serde(default)]
    conference_data: Option<ConferenceData>,
    #[serde(default)]
    attendees: Vec<serde_json::Value>,
    #[serde(default)]
    html_link: Option<String>,
    #[serde(default)]
    updated: Option<String>,
    #[serde(default)]
    event_type: Option<String>,
}

/// Returns (start_at, end_at, all_day, start_day, end_day).
fn resolve_times(start: &GTime, end: &GTime) -> Option<(String, String, bool, Option<String>, Option<String>)> {
    if let (Some(s), Some(e)) = (&start.date_time, &end.date_time) {
        return Some((normalise_instant(s)?, normalise_instant(e)?, false, None, None));
    }
    let sd = NaiveDate::parse_from_str(start.date.as_deref()?, "%Y-%m-%d").ok()?;
    let ed = end
        .date
        .as_deref()
        .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
        .unwrap_or_else(|| sd.succ_opt().unwrap_or(sd));
    Some((
        local_midnight_utc(sd),
        local_midnight_utc(ed),
        true,
        Some(sd.format("%Y-%m-%d").to_string()),
        Some(ed.format("%Y-%m-%d").to_string()),
    ))
}

fn video_link(e: &GEvent) -> Option<String> {
    e.conference_data
        .as_ref()
        .and_then(|c| {
            c.entry_points
                .iter()
                .find(|p| p.entry_point_type.as_deref() == Some("video"))
                .and_then(|p| p.uri.clone())
        })
        .or_else(|| e.hangout_link.clone())
}

pub fn parse_events(body: &str, account: &str, calendar_id: &str) -> AppResult<(Vec<EventRow>, Option<String>)> {
    let r: ListResp<GEvent> = serde_json::from_str(body)?;
    let rows = r
        .items
        .into_iter()
        .filter(|e| e.status.as_deref() != Some("cancelled"))
        .filter_map(|e| {
            let (start_at, end_at, all_day, start_day, end_day) =
                resolve_times(e.start.as_ref()?, e.end.as_ref()?)?;
            Some(EventRow {
                source: Source::Google,
                account: account.to_string(),
                calendar_id: calendar_id.to_string(),
                title: truncate_chars(e.summary.as_deref().unwrap_or("(no title)"), 300),
                start_at,
                end_at,
                all_day,
                start_day,
                end_day,
                location: e.location.clone().map(|l| truncate_chars(&l, 300)),
                meet_link: video_link(&e),
                attendees: e.attendees.len() as i64,
                status: e.status.clone().unwrap_or_else(|| "confirmed".into()),
                html_link: e.html_link.clone(),
                event_type: e.event_type.clone(),
                updated: e.updated.clone(),
                event_id: e.id,
            })
        })
        .collect();
    Ok((rows, r.next_page_token))
}

pub fn calendar_url(segments: &[&str]) -> AppResult<Url> {
    let mut url = Url::parse(BASE).map_err(|e| AppError::Internal(e.to_string()))?;
    url.path_segments_mut()
        .map_err(|_| AppError::Internal("calendar base URL".into()))?
        .pop_if_empty()
        .extend(segments);
    Ok(url)
}

pub fn events_url(calendar_id: &str, time_min: &str, time_max: &str, page: Option<&str>) -> AppResult<Url> {
    let mut url = calendar_url(&["calendars", calendar_id, "events"])?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("timeMin", time_min)
            .append_pair("timeMax", time_max)
            .append_pair("singleEvents", "true")
            .append_pair("orderBy", "startTime")
            .append_pair("maxResults", "250");
        if let Some(p) = page {
            q.append_pair("pageToken", p);
        }
    }
    Ok(url)
}

pub async fn fetch_calendars(token: &str) -> AppResult<Vec<CalendarMeta>> {
    let mut all = Vec::new();
    let mut page: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut url = calendar_url(&["users", "me", "calendarList"])?;
        if let Some(p) = &page {
            url.query_pairs_mut().append_pair("pageToken", p);
        }
        let body = http::send("Google Calendar", http::API.get(url).bearer_auth(token)).await?.text().await?;
        let (cals, next) = parse_calendar_list(&body)?;
        all.extend(cals);
        match next {
            Some(n) => page = Some(n),
            None => break,
        }
    }
    Ok(all)
}

pub async fn fetch_events(token: &str, account: &str, calendar_id: &str, min: &str, max: &str) -> AppResult<Vec<EventRow>> {
    let mut all = Vec::new();
    let mut page: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let url = events_url(calendar_id, min, max, page.as_deref())?;
        let body = http::send("Google Calendar", http::API.get(url).bearer_auth(token)).await?.text().await?;
        let (rows, next) = parse_events(&body, account, calendar_id)?;
        all.extend(rows);
        match next {
            Some(n) => page = Some(n),
            None => break,
        }
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r##"{"items":[
      {"id":"me@x.com","summary":"me@x.com","backgroundColor":"#9fe1e7","primary":true},
      {"id":"en.usa#holiday@group.v.calendar.google.com","summary":"Holidays","summaryOverride":"US holidays","selected":false},
      {"id":"gone","deleted":true}
    ],"nextPageToken":"p2"}"##;

    const EVENTS: &str = r#"{"items":[
      {"id":"e1","status":"confirmed","summary":"Standup","start":{"dateTime":"2026-10-06T09:00:00-04:00"},
       "end":{"dateTime":"2026-10-06T09:15:00-04:00"},"hangoutLink":"https://meet.google.com/abc",
       "attendees":[{"email":"a"},{"email":"b"}],"htmlLink":"https://calendar.google.com/e1","updated":"2026-10-01T00:00:00Z"},
      {"id":"e2","summary":"Offsite","start":{"date":"2026-10-07"},"end":{"date":"2026-10-09"},
       "conferenceData":{"entryPoints":[{"entryPointType":"phone","uri":"tel:1"},{"entryPointType":"video","uri":"https://zoom.us/j/1"}]}},
      {"id":"e3","status":"cancelled"},
      {"id":"e4","start":{"dateTime":"2026-10-06T10:00:00Z"},"end":{"dateTime":"2026-10-06T11:00:00Z"}}
    ]}"#;

    #[test]
    fn parses_calendar_list() {
        let (cals, next) = parse_calendar_list(LIST).unwrap();
        assert_eq!(cals.len(), 2);
        assert!(cals[0].primary && cals[0].selected);
        assert_eq!(cals[0].color.as_deref(), Some("#9fe1e7"));
        assert_eq!(cals[1].name, "US holidays");
        assert!(!cals[1].selected);
        assert_eq!(next.as_deref(), Some("p2"));
    }

    #[test]
    fn parses_events() {
        let (rows, next) = parse_events(EVENTS, "me@x.com", "primary").unwrap();
        assert!(next.is_none());
        assert_eq!(rows.len(), 3);
        let a = &rows[0];
        assert_eq!(a.start_at, "2026-10-06T13:00:00Z");
        assert_eq!(a.end_at, "2026-10-06T13:15:00Z");
        assert_eq!(a.meet_link.as_deref(), Some("https://meet.google.com/abc"));
        assert_eq!(a.attendees, 2);
        assert!(!a.all_day);
        let b = &rows[1];
        assert!(b.all_day);
        assert_eq!(b.start_day.as_deref(), Some("2026-10-07"));
        assert_eq!(b.end_day.as_deref(), Some("2026-10-09"));
        assert_eq!(b.meet_link.as_deref(), Some("https://zoom.us/j/1"));
        assert_eq!(rows[2].title, "(no title)");
        assert_eq!(rows[2].status, "confirmed");
    }

    #[test]
    fn events_url_encodes_calendar_id() {
        let u = events_url("en.usa#holiday@group.v.calendar.google.com", "2026-10-01T00:00:00Z", "2026-11-01T00:00:00Z", Some("tok")).unwrap();
        let s = u.as_str();
        assert!(s.starts_with("https://www.googleapis.com/calendar/v3/calendars/en.usa%23holiday@group.v.calendar.google.com/events?"));
        assert!(s.contains("singleEvents=true"));
        assert!(s.contains("pageToken=tok"));
        assert!(s.contains("timeMin=2026-10-01T00%3A00%3A00Z"));
    }
}
