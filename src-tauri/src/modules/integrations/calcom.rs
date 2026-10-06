//! Cal.com API v2: upcoming bookings merged into the events table.
//! Responses are parsed from `serde_json::Value` because the shape changed
//! between API versions (cursor vs take/skip, `data: [..]` vs `data.bookings`).

use serde_json::Value;

use crate::core::http;
use super::calendars::{EventRow, Source, CALCOM_CALENDAR_ID};
use crate::core::text::truncate_chars;
use crate::core::time::normalise_instant;
use crate::core::error::{AppError, AppResult};
use crate::core::secrets;

pub const SECRET: &str = "integrations.calcom";
const BASE: &str = "https://api.cal.com/v2";
const BOOKINGS_VERSION: &str = "2026-05-01";
const MAX_PAGES: usize = 5;

pub async fn api_key() -> AppResult<Option<String>> {
    let key = tokio::task::spawn_blocking(|| secrets::get(SECRET)).await??;
    Ok(key.filter(|k| !k.trim().is_empty()))
}

fn str_at<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| v.get(*k).and_then(Value::as_str)).filter(|s| !s.is_empty())
}

/// The bookings array, whichever envelope the API used.
fn bookings_array(v: &Value) -> Vec<Value> {
    let data = v.get("data").unwrap_or(v);
    data.as_array()
        .or_else(|| data.get("bookings").and_then(Value::as_array))
        .cloned()
        .unwrap_or_default()
}

/// Next-page hint: a cursor string, or `Some(None)`-style take/skip flag.
#[derive(Debug, PartialEq)]
pub enum NextPage {
    Cursor(String),
    Skip(u64),
    Done,
}

pub fn next_page(v: &Value, skip: u64, got: usize) -> NextPage {
    let p = v.get("pagination").or_else(|| v.get("data").and_then(|d| d.get("pagination")));
    let Some(p) = p else { return NextPage::Done };
    if let Some(c) = str_at(p, &["nextCursor", "cursor"]) {
        return NextPage::Cursor(c.to_string());
    }
    let has_next = p.get("hasNextPage").and_then(Value::as_bool).unwrap_or(false);
    if has_next && got > 0 {
        return NextPage::Skip(skip + got as u64);
    }
    NextPage::Done
}

fn http_url(s: &str) -> Option<String> {
    (s.starts_with("https://") || s.starts_with("http://")).then(|| s.to_string())
}

pub fn parse_bookings(v: &Value, account: &str) -> Vec<EventRow> {
    bookings_array(v)
        .iter()
        .filter_map(|b| {
            let status = str_at(b, &["status"]).unwrap_or("accepted").to_lowercase();
            if matches!(status.as_str(), "cancelled" | "canceled" | "rejected") {
                return None;
            }
            let uid = str_at(b, &["uid"])
                .map(str::to_string)
                .or_else(|| b.get("id").map(|i| i.to_string().trim_matches('"').to_string()))?;
            let start_at = normalise_instant(str_at(b, &["start", "startTime"])?)?;
            let end_at = normalise_instant(str_at(b, &["end", "endTime"])?)?;
            let location = str_at(b, &["location"]).map(str::to_string);
            let meet_link = str_at(b, &["meetingUrl", "videoCallUrl"])
                .and_then(http_url)
                .or_else(|| location.as_deref().and_then(http_url));
            let event_type = b
                .get("eventType")
                .and_then(|t| str_at(t, &["title", "slug"]))
                .map(str::to_string);
            let attendees = b.get("attendees").and_then(Value::as_array).map_or(0, |a| a.len() as i64);
            Some(EventRow {
                source: Source::Calcom,
                account: account.to_string(),
                calendar_id: CALCOM_CALENDAR_ID.into(),
                title: truncate_chars(str_at(b, &["title"]).unwrap_or("Cal.com booking"), 300),
                start_at,
                end_at,
                all_day: false,
                start_day: None,
                end_day: None,
                location: location.map(|l| truncate_chars(&l, 300)),
                meet_link,
                attendees,
                status,
                html_link: Some(format!("https://app.cal.com/booking/{uid}")),
                event_type,
                updated: str_at(b, &["updatedAt"]).map(str::to_string),
                event_id: uid,
            })
        })
        .collect()
}

/// The signed-in Cal.com user's email (or username), via `GET /v2/me`.
pub async fn me(key: &str) -> AppResult<String> {
    let req = http::API.get(format!("{BASE}/me")).bearer_auth(key);
    let v: Value = http::get_json("Cal.com", req).await?;
    let d = v.get("data").unwrap_or(&v);
    str_at(d, &["email", "username"])
        .map(str::to_string)
        .ok_or_else(|| AppError::External("Cal.com did not return the account".into()))
}

pub async fn fetch_upcoming(key: &str, account: &str, after_start: &str) -> AppResult<Vec<EventRow>> {
    let mut rows = Vec::new();
    let mut page = NextPage::Skip(0);
    for _ in 0..MAX_PAGES {
        let mut req = http::API
            .get(format!("{BASE}/bookings"))
            .bearer_auth(key)
            .header("cal-api-version", BOOKINGS_VERSION)
            .query(&[("status", "upcoming"), ("afterStart", after_start)]);
        let skip = match &page {
            NextPage::Cursor(c) => {
                req = req.query(&[("cursor", c.as_str())]);
                0
            }
            NextPage::Skip(0) => 0,
            NextPage::Skip(s) => {
                req = req.query(&[("skip", s.to_string())]);
                *s
            }
            NextPage::Done => break,
        };
        let v: Value = http::get_json("Cal.com", req).await?;
        let batch = parse_bookings(&v, account);
        let got = bookings_array(&v).len();
        rows.extend(batch);
        page = next_page(&v, skip, got);
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_current_shape() {
        let v = json!({"status":"success","data":[
          {"uid":"u1","title":"Intro call","start":"2026-10-07T15:00:00.000Z","end":"2026-10-07T15:30:00.000Z",
           "status":"accepted","meetingUrl":"https://app.cal.com/video/u1","attendees":[{"name":"A"}],
           "eventType":{"id":1,"slug":"intro"}},
          {"uid":"u2","title":"Gone","start":"2026-10-08T15:00:00Z","end":"2026-10-08T15:30:00Z","status":"cancelled"}
        ],"pagination":{"nextCursor":"c2","hasNextPage":true}});
        let rows = parse_bookings(&v, "me@x.com");
        assert_eq!(rows.len(), 1);
        let r = &rows[0];
        assert_eq!(r.source, Source::Calcom);
        assert_eq!(r.start_at, "2026-10-07T15:00:00Z");
        assert_eq!(r.meet_link.as_deref(), Some("https://app.cal.com/video/u1"));
        assert_eq!(r.event_type.as_deref(), Some("intro"));
        assert_eq!(r.attendees, 1);
        assert_eq!(r.html_link.as_deref(), Some("https://app.cal.com/booking/u1"));
        assert_eq!(next_page(&v, 0, 2), NextPage::Cursor("c2".into()));
    }

    #[test]
    fn parses_legacy_shape() {
        let v = json!({"status":"success","data":{"bookings":[
          {"id":42,"title":"Sync","startTime":"2026-10-07T10:00:00+02:00","endTime":"2026-10-07T11:00:00+02:00",
           "location":"https://zoom.us/j/9"}
        ],"pagination":{"totalItems":30,"hasNextPage":true}}});
        let rows = parse_bookings(&v, "cal.com");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].event_id, "42");
        assert_eq!(rows[0].start_at, "2026-10-07T08:00:00Z");
        assert_eq!(rows[0].meet_link.as_deref(), Some("https://zoom.us/j/9"));
        assert_eq!(next_page(&v, 0, 1), NextPage::Skip(1));
    }

    #[test]
    fn no_pagination_means_done() {
        let v = json!({"data":[]});
        assert!(parse_bookings(&v, "x").is_empty());
        assert_eq!(next_page(&v, 0, 0), NextPage::Done);
    }
}
