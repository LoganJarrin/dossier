//! Google Calendar writes, limited to calendars Dossier created itself. The
//! `calendar.app.created` scope already confines Google's side to those; this
//! client also refuses any id that is not a secondary calendar, so a bug can
//! never reach the primary calendar or someone else's.

use chrono::NaiveDateTime;
use reqwest::{RequestBuilder, StatusCode};
use serde::Deserialize;
use serde_json::{json, Value};

use super::calendar::calendar_url;
use crate::core::error::{AppError, AppResult};
use crate::core::http;

const SERVICE: &str = "Google Calendar";
const MAX_PAGES: usize = 10;
/// Private extended properties that mark and key Dossier's events.
pub const APP_KEY: &str = "dossierApp";
pub const ID_KEY: &str = "dossierId";
pub const HASH_KEY: &str = "dossierHash";
const SECONDARY_SUFFIX: &str = "@group.calendar.google.com";

/// One event as Dossier wants it. Times are local wall times in `time_zone`.
#[derive(Debug, Clone, PartialEq)]
pub struct EventBody {
    /// Which feature owns the event (e.g. "study"); used to list only ours.
    pub app: String,
    /// Stable id across syncs, so a re-sync updates instead of duplicating.
    pub dossier_id: String,
    /// Fingerprint of everything below; unchanged means no update is sent.
    pub fingerprint: String,
    pub summary: String,
    pub description: String,
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
    pub time_zone: String,
    pub popup_minutes: u32,
}

const LOCAL: &str = "%Y-%m-%dT%H:%M:%S";

impl EventBody {
    /// The Calendar v3 event resource (used for insert and full update).
    pub fn to_json(&self) -> Value {
        json!({
            "summary": self.summary,
            "description": self.description,
            "start": { "dateTime": self.start.format(LOCAL).to_string(), "timeZone": self.time_zone },
            "end": { "dateTime": self.end.format(LOCAL).to_string(), "timeZone": self.time_zone },
            "reminders": {
                "useDefault": false,
                "overrides": [{ "method": "popup", "minutes": self.popup_minutes }],
            },
            "transparency": "opaque",
            "extendedProperties": { "private": {
                APP_KEY: self.app,
                ID_KEY: self.dossier_id,
                HASH_KEY: self.fingerprint,
            }},
        })
    }
}

/// An event already on the calendar, as far as syncing cares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteEvent {
    pub event_id: String,
    pub dossier_id: Option<String>,
    pub fingerprint: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    #[serde(default)]
    items: Vec<Item>,
    #[serde(default)]
    next_page_token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    id: String,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    extended_properties: Option<Props>,
}

#[derive(Deserialize)]
struct Props {
    #[serde(default)]
    private: Option<serde_json::Map<String, Value>>,
}

pub fn parse_events_page(body: &str) -> AppResult<(Vec<RemoteEvent>, Option<String>)> {
    let page: Page = serde_json::from_str(body)?;
    let events = page
        .items
        .into_iter()
        .filter(|i| i.status.as_deref() != Some("cancelled"))
        .map(|i| {
            let private = i.extended_properties.and_then(|p| p.private).unwrap_or_default();
            let get = |k: &str| private.get(k).and_then(Value::as_str).map(str::to_string);
            RemoteEvent { dossier_id: get(ID_KEY), fingerprint: get(HASH_KEY), event_id: i.id }
        })
        .collect();
    Ok((events, page.next_page_token))
}

/// Refuse anything but a secondary calendar of this account.
pub fn check_target(account: &str, calendar_id: &str) -> AppResult<()> {
    let id = calendar_id.trim();
    let secondary = id.len() > SECONDARY_SUFFIX.len() && id.ends_with(SECONDARY_SUFFIX);
    if id.eq_ignore_ascii_case("primary") || id.eq_ignore_ascii_case(account) || !secondary {
        return Err(AppError::Internal(format!("refusing to write to calendar {id}: not a Dossier calendar")));
    }
    Ok(())
}

/// Send and return (status, body). Network errors never include the URL.
async fn send_raw(req: RequestBuilder) -> AppResult<(StatusCode, String)> {
    let res = req.send().await.map_err(|e| {
        let why = if e.is_timeout() { "timed out" } else { "connection error" };
        AppError::External(format!("{SERVICE} is unreachable ({why})."))
    })?;
    let status = res.status();
    let body = res.text().await.unwrap_or_default();
    Ok((status, body))
}

fn fail(status: StatusCode, body: &str) -> AppError {
    AppError::External(format!("{SERVICE} answered HTTP {}: {}", status.as_u16(), http::error_detail(body)))
}

/// Create a secondary calendar and return its id.
pub async fn create_calendar(token: &str, summary: &str, time_zone: &str) -> AppResult<String> {
    #[derive(Deserialize)]
    struct Created {
        id: String,
    }
    let url = calendar_url(&["calendars"])?;
    let body = json!({ "summary": summary, "timeZone": time_zone });
    let req = http::API.post(url).bearer_auth(token).json(&body);
    let created: Created = http::get_json(SERVICE, req).await?;
    Ok(created.id)
}

/// Whether the calendar still exists (the user may have deleted it).
pub async fn calendar_exists(token: &str, account: &str, calendar_id: &str) -> AppResult<bool> {
    check_target(account, calendar_id)?;
    let url = calendar_url(&["calendars", calendar_id])?;
    let (status, body) = send_raw(http::API.get(url).bearer_auth(token)).await?;
    match status {
        s if s.is_success() => Ok(true),
        StatusCode::NOT_FOUND | StatusCode::GONE => Ok(false),
        s => Err(fail(s, &body)),
    }
}

/// Dossier's events for `app` overlapping `[time_min, time_max)` (RFC 3339).
pub async fn list_app_events(
    token: &str,
    account: &str,
    calendar_id: &str,
    app: &str,
    (time_min, time_max): (&str, &str),
) -> AppResult<Vec<RemoteEvent>> {
    check_target(account, calendar_id)?;
    let mut all = Vec::new();
    let mut page: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut url = calendar_url(&["calendars", calendar_id, "events"])?;
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("timeMin", time_min)
                .append_pair("timeMax", time_max)
                .append_pair("singleEvents", "true")
                .append_pair("maxResults", "250")
                .append_pair("privateExtendedProperty", &format!("{APP_KEY}={app}"));
            if let Some(p) = &page {
                q.append_pair("pageToken", p);
            }
        }
        let body = http::send(SERVICE, http::API.get(url).bearer_auth(token)).await?.text().await?;
        let (events, next) = parse_events_page(&body)?;
        all.extend(events);
        match next {
            Some(n) => page = Some(n),
            None => break,
        }
    }
    Ok(all)
}

pub async fn insert_event(token: &str, account: &str, calendar_id: &str, ev: &EventBody) -> AppResult<String> {
    #[derive(Deserialize)]
    struct Inserted {
        id: String,
    }
    check_target(account, calendar_id)?;
    let url = calendar_url(&["calendars", calendar_id, "events"])?;
    let req = http::API.post(url).bearer_auth(token).json(&ev.to_json());
    let inserted: Inserted = http::get_json(SERVICE, req).await?;
    Ok(inserted.id)
}

/// Full replace, so fields Dossier no longer sets are cleared too.
pub async fn update_event(token: &str, account: &str, calendar_id: &str, event_id: &str, ev: &EventBody) -> AppResult<()> {
    check_target(account, calendar_id)?;
    let url = calendar_url(&["calendars", calendar_id, "events", event_id])?;
    http::send(SERVICE, http::API.put(url).bearer_auth(token).json(&ev.to_json())).await?;
    Ok(())
}

/// Delete; an event that is already gone counts as deleted.
pub async fn delete_event(token: &str, account: &str, calendar_id: &str, event_id: &str) -> AppResult<()> {
    check_target(account, calendar_id)?;
    let url = calendar_url(&["calendars", calendar_id, "events", event_id])?;
    let (status, body) = send_raw(http::API.delete(url).bearer_auth(token)).await?;
    match status {
        s if s.is_success() => Ok(()),
        StatusCode::NOT_FOUND | StatusCode::GONE => Ok(()),
        s => Err(fail(s, &body)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn body() -> EventBody {
        let day = NaiveDate::from_ymd_opt(2026, 10, 13).unwrap();
        EventBody {
            app: "study".into(),
            dossier_id: "study:2026-10-13:e".into(),
            fingerprint: "abc".into(),
            summary: "Deep block".into(),
            description: "5:00–6:30".into(),
            start: day.and_hms_opt(17, 0, 0).unwrap(),
            end: day.and_hms_opt(18, 30, 0).unwrap(),
            time_zone: "Asia/Bangkok".into(),
            popup_minutes: 5,
        }
    }

    #[test]
    fn event_json_has_local_times_reminder_and_private_keys() {
        let v = body().to_json();
        assert_eq!(v["start"]["dateTime"], "2026-10-13T17:00:00");
        assert_eq!(v["end"]["timeZone"], "Asia/Bangkok");
        assert_eq!(v["reminders"]["useDefault"], false);
        assert_eq!(v["reminders"]["overrides"][0]["minutes"], 5);
        assert_eq!(v["reminders"]["overrides"][0]["method"], "popup");
        assert_eq!(v["extendedProperties"]["private"][ID_KEY], "study:2026-10-13:e");
        assert_eq!(v["extendedProperties"]["private"][APP_KEY], "study");
        assert_eq!(v["extendedProperties"]["private"][HASH_KEY], "abc");
    }

    #[test]
    fn parses_remote_events() {
        let page = r#"{"items":[
          {"id":"g1","extendedProperties":{"private":{"dossierId":"study:2026-10-13:e","dossierHash":"abc"}}},
          {"id":"g2"},
          {"id":"g3","status":"cancelled","extendedProperties":{"private":{"dossierId":"x"}}}
        ],"nextPageToken":"n"}"#;
        let (events, next) = parse_events_page(page).unwrap();
        assert_eq!(next.as_deref(), Some("n"));
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].dossier_id.as_deref(), Some("study:2026-10-13:e"));
        assert_eq!(events[0].fingerprint.as_deref(), Some("abc"));
        assert_eq!(events[1].dossier_id, None);
    }

    #[test]
    fn only_secondary_calendars_are_writable() {
        let me = "me@gmail.com";
        assert!(check_target(me, "abc123@group.calendar.google.com").is_ok());
        assert!(check_target(me, "primary").is_err());
        assert!(check_target(me, "PRIMARY").is_err());
        assert!(check_target(me, me).is_err());
        assert!(check_target(me, "en.usa#holiday@group.v.calendar.google.com").is_err());
        assert!(check_target(me, "@group.calendar.google.com").is_err());
        assert!(check_target(me, "").is_err());
    }
}
