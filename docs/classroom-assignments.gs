/**
 * Google Classroom → "Assignments" calendar.
 *
 * Runs in your school Google account (script.google.com) with the
 * Google Classroom advanced service enabled. Every hour it copies each active
 * course's assignments into a calendar the account owns, so that calendar's
 * secret iCal address can be subscribed to in Dossier (Settings → Connected
 * accounts → Subscribe by ICS URL). Turned-in or returned work gets a ✓.
 *
 * Install: paste, add the "Google Classroom API" service, set the scopes in
 * appsscript.json (docs/classroom-appsscript.json), run `setup` once.
 * The manifest's "timeZone" (America/New_York there) is only an example:
 * set it to your own IANA zone, since all-day due dates are formatted in it.
 */

const CAL_NAME = 'Assignments';
const LOOKBACK_DAYS = 14;
const AHEAD_DAYS = 150;
const TIMED_MINUTES = 15;
const UNDATED_DAYS = 45;
const DONE_STATES = ['TURNED_IN', 'RETURNED'];

/** Run once: first sync plus an hourly trigger. */
function setup() {
  ScriptApp.getProjectTriggers()
    .filter((t) => t.getHandlerFunction() === 'syncAssignments')
    .forEach((t) => ScriptApp.deleteTrigger(t));
  ScriptApp.newTrigger('syncAssignments').timeBased().everyHours(1).create();
  syncAssignments();
}

function syncAssignments() {
  const cal = getCalendar_();
  const now = Date.now();
  const from = new Date(now - LOOKBACK_DAYS * 864e5);
  const to = new Date(now + AHEAD_DAYS * 864e5);
  const existing = {};
  cal.getEvents(new Date(from.getTime() - 864e5), new Date(to.getTime() + 864e5)).forEach((e) => {
    const id = e.getTag('cwId');
    if (id) existing[id] = e;
  });

  // The Classroom API gives due times and turned-in state; if the school blocks
  // coursework reads, fall back to copying Classroom's own class calendars.
  let items = apiItems_(from, to);
  if (items === null) {
    console.log('Classroom API coursework is blocked; copying the Classroom calendars instead.');
    items = calendarItems_(from, to);
  }
  const seen = {};
  items.forEach((a) => {
    seen[a.id] = true;
    upsert_(cal, existing[a.id], a);
  });

  // Assignments that were deleted or unassigned: remove their events (never past ones).
  Object.keys(existing).forEach((id) => {
    const e = existing[id];
    if (!seen[id] && e.getStartTime() >= from) e.deleteEvent();
  });
  console.log('Synced ' + items.length + ' assignments.');
}

/** Assignments from the Classroom API, or null when coursework reads are denied. */
function apiItems_(from, to) {
  const items = [];
  let denied = 0;
  const courses = courses_();
  courses.forEach((course) => {
    const work = courseWork_(course.id);
    if (work === null) {
      denied += 1;
      return;
    }
    work.forEach((cw) => {
      if (!cw.dueDate) {
        const undated = undatedItem_(course, cw, from);
        if (undated) items.push(undated);
        return;
      }
      const timed = Boolean(cw.dueTime && (cw.dueTime.hours !== undefined || cw.dueTime.minutes !== undefined));
      const due = dueOf_(cw, timed);
      if (due < from || due > to) return;
      items.push({
        id: cw.id,
        title: (isDone_(course.id, cw.id) ? '✓ ' : '') + course.name + ': ' + cw.title,
        description: [cw.alternateLink, cw.maxPoints ? cw.maxPoints + ' points' : ''].filter(Boolean).join('\n'),
        due: due,
        timed: timed,
      });
    });
  });
  return courses.length > 0 && denied === courses.length ? null : items;
}

/**
 * Work with no due date sits on today as an all-day "No due date" item until
 * it is turned in, so it stays visible instead of disappearing. Only work
 * posted in the last UNDATED_DAYS days counts, so old optional posts don't pile up.
 */
function undatedItem_(course, cw, from) {
  const posted = new Date(cw.creationTime || cw.updateTime || 0);
  if (posted < new Date(Date.now() - UNDATED_DAYS * 864e5)) return null;
  if (isDone_(course.id, cw.id)) return null;
  const today = new Date();
  return {
    id: cw.id,
    title: 'No due date · ' + course.name + ': ' + cw.title,
    description: [cw.alternateLink, cw.maxPoints ? cw.maxPoints + ' points' : ''].filter(Boolean).join('\n'),
    due: new Date(today.getFullYear(), today.getMonth(), today.getDate()),
    timed: false,
  };
}

/** Fallback: every Classroom class calendar this account can see (no ✓ state). */
function calendarItems_(from, to) {
  const items = [];
  CalendarApp.getAllCalendars()
    .filter((c) => /classroom/i.test(c.getId()))
    .forEach((c) => {
      c.getEvents(from, to).forEach((e) => {
        const allDay = e.isAllDayEvent();
        items.push({
          id: 'cal:' + e.getId() + ':' + e.getStartTime().getTime(),
          title: c.getName() + ': ' + e.getTitle(),
          description: e.getDescription() || '',
          due: allDay ? e.getAllDayStartDate() : e.getStartTime(),
          timed: !allDay,
        });
      });
    });
  return items;
}

function upsert_(cal, ev, a) {
  const start = a.due;
  const end = new Date(a.due.getTime() + TIMED_MINUTES * 6e4);
  if (ev && ev.isAllDayEvent() === a.timed) {
    ev.deleteEvent();
    ev = null;
  }
  if (!ev) {
    ev = a.timed
      ? cal.createEvent(a.title, start, end, { description: a.description })
      : cal.createAllDayEvent(a.title, start, { description: a.description });
    ev.setTag('cwId', a.id);
    return;
  }
  if (ev.getTitle() !== a.title) ev.setTitle(a.title);
  if (ev.getDescription() !== a.description) ev.setDescription(a.description);
  if (a.timed && ev.getStartTime().getTime() !== start.getTime()) ev.setTime(start, end);
  if (!a.timed && ev.getAllDayStartDate().getTime() !== start.getTime()) ev.setAllDayDate(start);
}

/** Classroom stores due date/time in UTC; a date with no time is a plain day. */
function dueOf_(cw, timed) {
  const d = cw.dueDate;
  if (!timed) return new Date(d.year, d.month - 1, d.day);
  return new Date(Date.UTC(d.year, d.month - 1, d.day, cw.dueTime.hours || 0, cw.dueTime.minutes || 0));
}

function isDone_(courseId, cwId) {
  try {
    const res = Classroom.Courses.CourseWork.StudentSubmissions.list(courseId, cwId, { userId: 'me' });
    const sub = (res.studentSubmissions || [])[0];
    return Boolean(sub && DONE_STATES.indexOf(sub.state) !== -1);
  } catch (e) {
    return false;
  }
}

function courses_() {
  return pages_((token) => Classroom.Courses.list({ studentId: 'me', courseStates: ['ACTIVE'], pageToken: token }), 'courses');
}

function courseWork_(courseId) {
  try {
    return pages_((token) => Classroom.Courses.CourseWork.list(courseId, { pageToken: token }), 'courseWork');
  } catch (e) {
    return null;
  }
}

function pages_(fetch, key) {
  const out = [];
  let token;
  do {
    const res = fetch(token);
    (res[key] || []).forEach((x) => out.push(x));
    token = res.nextPageToken;
  } while (token);
  return out;
}

function getCalendar_() {
  const owned = CalendarApp.getOwnedCalendarsByName(CAL_NAME);
  return owned.length ? owned[0] : CalendarApp.createCalendar(CAL_NAME, { color: CalendarApp.Color.RED });
}

/**
 * Live feed: deploy as a web app (Execute as: Me) and subscribe to its URL in
 * Dossier. Each fetch reads Classroom directly, so there is no Google iCal lag.
 */
function doGet() {
  const now = Date.now();
  const from = new Date(now - LOOKBACK_DAYS * 864e5);
  const to = new Date(now + AHEAD_DAYS * 864e5);
  const items = apiItems_(from, to) || calendarItems_(from, to);
  return ContentService.createTextOutput(toIcs_(items)).setMimeType(ContentService.MimeType.ICAL);
}

function toIcs_(items) {
  const stamp = icsUtc_(new Date());
  const lines = ['BEGIN:VCALENDAR', 'VERSION:2.0', 'PRODID:-//Dossier//Classroom Assignments//EN', 'X-WR-CALNAME:Assignments'];
  items.forEach((a) => {
    lines.push('BEGIN:VEVENT', 'UID:' + a.id + '@classroom', 'DTSTAMP:' + stamp);
    if (a.timed) {
      lines.push('DTSTART:' + icsUtc_(a.due), 'DTEND:' + icsUtc_(new Date(a.due.getTime() + TIMED_MINUTES * 6e4)));
    } else {
      const next = new Date(a.due.getFullYear(), a.due.getMonth(), a.due.getDate() + 1);
      lines.push('DTSTART;VALUE=DATE:' + icsDay_(a.due), 'DTEND;VALUE=DATE:' + icsDay_(next));
    }
    lines.push('SUMMARY:' + icsText_(a.title));
    if (a.description) lines.push('DESCRIPTION:' + icsText_(a.description));
    lines.push('END:VEVENT');
  });
  lines.push('END:VCALENDAR');
  return lines.join('\r\n') + '\r\n';
}

function icsUtc_(d) {
  return Utilities.formatDate(d, 'UTC', "yyyyMMdd'T'HHmmss'Z'");
}

function icsDay_(d) {
  return Utilities.formatDate(d, Session.getScriptTimeZone(), 'yyyyMMdd');
}

function icsText_(s) {
  return String(s).replace(/\\/g, '\\\\').replace(/;/g, '\;').replace(/,/g, '\\,').replace(/\r?\n/g, '\\n');
}
