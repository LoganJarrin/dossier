# Integrations research (verified 2026-10-06)

## Google Calendar + Gmail, multiple accounts
- OAuth "Desktop app" client; loopback redirect `http://127.0.0.1:<ephemeral>`; PKCE S256; `access_type=offline&prompt=consent`
  (+ `login_hint`/`prompt=select_account` for additional accounts). Custom URI schemes are not allowed by Google.
- client_secret is still needed in practice for Desktop clients; Google treats it as non-confidential. The user supplies
  client id + secret in Settings (stored in keychain) — never committed.
- Scopes: `openid email`, `https://www.googleapis.com/auth/calendar.readonly`, `https://www.googleapis.com/auth/gmail.readonly`,
  plus two narrow write scopes (added 2026-10-12):
  - `https://www.googleapis.com/auth/calendar.app.created`: create secondary calendars and manage events only on calendars
    the app created. Used for the "Dossier · Study" calendar. It cannot touch the primary or any other calendar.
  - `https://www.googleapis.com/auth/drive.file`: only files the app creates or the user opens with it (backups).
    Needs the Google Drive API enabled in the Cloud project.
- Granted scopes are recorded per account from the token response's space-separated `scope` field
  (`integrations_google_accounts.granted_scopes`, migration `integrations_004_granted_scopes`); with granular consent the
  user may untick some. NULL = connected before recording, treated as the original read-only set.
  `google::scopes::has_scope(conn, account, scope)` answers; accounts without `calendar.app.created` show
  "Reconnect to allow writing study blocks" on their row.
- Testing-mode consent screens expire refresh tokens after 7 days; set the consent screen to "In production" (unverified,
  personal use, <100 users) to avoid weekly re-auth.
- Crates: `oauth2` 5.0 (reqwest + rustls), `reqwest` 0.13.
- Calendar: `GET https://www.googleapis.com/calendar/v3/users/me/calendarList`, `GET …/calendars/{id}/events?timeMin&timeMax&singleEvents=true&orderBy=startTime`.
- Calendar writes (`google/calendar_write.rs`, only ids ending `@group.calendar.google.com`, never `primary`):
  `POST /calendars {summary, timeZone}` → id; `GET /calendars/{id}` (404/410 = deleted by the user, recreate);
  `GET …/events?privateExtendedProperty=dossierApp%3Dstudy&timeMin&timeMax&singleEvents=true`;
  `POST …/events`, `PUT …/events/{eventId}` (full replace), `DELETE …/events/{eventId}` (404/410 = already gone).
  Events carry `extendedProperties.private` `{dossierApp, dossierId: "study:<day>:<block>", dossierHash}` so a re-sync
  updates by id and skips unchanged events; start/end are local `dateTime` + IANA `timeZone`; one popup reminder 5 min before.
- Gmail: `users.messages.list?q=is:unread newer_than:3d&maxResults=100` (promotions and social included so they can be
  filed), then `messages.get?format=metadata` with `metadataHeaders` From, To, Cc, Subject, Date, List-Id,
  List-Unsubscribe, Precedence, Auto-Submitted (8 reads in flight; returns `snippet` and `labelIds` such as
  CATEGORY_PROMOTIONS/SOCIAL/UPDATES/FORUMS/PERSONAL). GitHub's List-Id is `owner/repo <repo.owner.github.com>`.
  "Mark read" needs `gmail.modify`, so folders only hide rows locally. The digest sends only Important + School headers
  and snippets to Claude; strip addresses/phones; per-account "exclude from AI" toggle.

## School calendars without OAuth (secret iCal address)
- School Google Workspace domains often block third-party OAuth apps. Google Calendar's per-calendar settings expose
  "Secret address in iCal format" (`https://calendar.google.com/calendar/ical/<id>/private-<token>/basic.ics`); Apple and
  Outlook publish `webcal://` links. `webcal(s)://` is fetched as `https://`; plain `http://` is refused.
- The address is a credential: stored only in the keychain as `integrations.ics.<id>`, never returned to the webview or
  put in errors (reqwest errors are mapped by hand because their text contains the URL); the UI shows only the host.
- Fetched on subscribe (a bad link saves nothing) and every 30 min (`ics` job), 30 s timeout, 16 MB cap, must start with
  `BEGIN:VCALENDAR` (content-type ignored; up to 5 https-only redirects, so Apps Script `…/exec` web apps work).
  Parsed with `study/ics/` (`parse_events`): RFC 5545 recurrence via the `rrule` crate (every FREQ, BYDAY ordinals,
  BYMONTHDAY, BYSETPOS, COUNT/UNTIL), RDATE/EXDATE, RECURRENCE-ID overrides and cancelled instances; TZIDs resolve
  via IANA, vendor paths, Windows names, VTIMEZONE, X-WR-TIMEZONE, then Study's zone. Series that began before the
  window are expanded into it (bounded: 2,000 kept / 50,000 scanned per rule). Window −14…+120 days in Study's timezone.
- Stored in `integrations_ics_calendars` (migration `integrations_005_ics_calendars`) and `integrations_events` with
  source `ics`, account `ics`, so Home, the calendar view, ⌘K search and Study's school timetable read them like Google
  calendars. Event ids hash the UID plus the occurrence's original start; each sync replaces the window.

## Cal.com API v2
- `Authorization: Bearer cal_live_…`, base `https://api.cal.com/v2`, 120 req/min.
- `GET /v2/bookings?status=upcoming&afterStart=<ISO>` with header `cal-api-version: 2026-05-01` (`limit`, cursor
  pagination); older docs show `2024-08-13` with take/skip — handle both shapes defensively.
- `GET /v2/event-types` (`cal-api-version: 2024-06-14`), `GET /v2/me`.
- "Cal.ai" = Cal.com's AI phone agent (no separate API). "Cal AI" the calorie app has no API; route via Apple Health export.

## AI news feeds (all resolved 2026-10-06)
openai.com/news/rss.xml · deepmind.google/blog/rss.xml (gzip) · blog.google/technology/ai/rss/ · research.google/blog/rss/ ·
engineering.fb.com/category/ai-research/feed/ · huggingface.co/blog/feed.xml · mistral.ai/rss.xml ·
techcrunch.com/category/artificial-intelligence/feed/ · theverge.com/rss/ai-artificial-intelligence/index.xml ·
technologyreview.com/topic/artificial-intelligence/feed · arstechnica.com/ai/feed/ · news.mit.edu/rss/topic/artificial-intelligence2 ·
simonwillison.net/atom/everything/ · rss.arxiv.org/rss/cs.AI · rss.arxiv.org/atom/cs.CL ·
hn.algolia.com/api/v1/search_by_date?query=AI&tags=story&numericFilters=points%3E100
Anthropic has no official feed; community mirror: raw.githubusercontent.com/Olshansk/rss-feeds/main/feeds/feed_anthropic_news.xml
Parse with `feed-rs`. Dedup: normalised URL unique key; cluster same story by title trigram Jaccard > 0.6 within 48 h.
Neutral prompt: attribute every claim to a named source, separate lab claims from independent reporting, no evaluative
adjectives, flag disagreements; JSON output `{headline, facts[], claims_by_source[], disagreements[], sources[]}`.
Anthropic Messages API: `POST https://api.anthropic.com/v1/messages`, headers `x-api-key`, `anthropic-version: 2023-06-01`;
model `claude-sonnet-5-5` for the digest; `cache_control: {"type":"ephemeral"}` on the static system block.

## Workout data sources
Hevy API (`https://api.hevyapp.com`, header `api-key`, Pro only): `/v1/workouts`, `/v1/workouts/events?since=`.
Strava OAuth (`activity:read_all`). Apple Health via the "Health Auto Export" iOS app writing JSON to an iCloud Drive folder
that Dossier watches. CSV import (Hevy/Strong) as a fallback.
