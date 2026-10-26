import type { CalendarEvent } from "../api.ts";

/** Google copies carry links, guests and Meet details, so they win over Cal.com and iCal copies. */
const RANK: Record<CalendarEvent["source"], number> = { google: 0, calcom: 1, ics: 2 };

const normTitle = (t: string) => t.trim().replace(/\s+/g, " ").toLowerCase();

/** Same title at the same time (or on the same days, for all-day events) is the same event. */
function eventKey(e: CalendarEvent): string {
  const title = normTitle(e.title);
  if (e.allDay) return `d|${title}|${e.startDay ?? e.startAt}|${e.endDay ?? e.endAt}`;
  return `t|${title}|${Date.parse(e.startAt)}|${Date.parse(e.endAt)}`;
}

/**
 * Collapse copies of one event that arrive from several calendars, such as an
 * iCal subscription of a calendar the Google account already syncs. The best
 * copy is kept in the first copy's position; `alsoIn` names the other calendars.
 * Returns new objects and leaves the input unchanged.
 */
export function dedupeEvents(events: CalendarEvent[]): CalendarEvent[] {
  const groups = new Map<string, CalendarEvent[]>();
  for (const e of events) {
    const key = eventKey(e);
    groups.set(key, [...(groups.get(key) ?? []), e]);
  }
  return [...groups.values()].map((copies) => {
    if (copies.length === 1) return copies[0];
    const best = copies.reduce((a, b) => (RANK[b.source] < RANK[a.source] ? b : a));
    const others = [...new Set(copies.filter((c) => c !== best).map((c) => c.calendarName))].filter(
      (name) => name && name !== best.calendarName,
    );
    return others.length ? { ...best, alsoIn: others } : { ...best };
  });
}
