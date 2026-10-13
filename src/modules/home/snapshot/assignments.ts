import { useMemo } from "react";
import { useEvents, type CalendarEvent } from "@/modules/integrations/api";
import { dedupeEvents } from "@/modules/integrations/lib/dedupe";
import { eventDay, mondayOf, parseDay } from "../week/dates";

/** One Classroom assignment from the "Assignments" iCal calendar. */
export type Assignment = {
  key: string;
  /** Title without the ✓ the Apps Script adds to turned-in work. */
  title: string;
  /** Local due day, `YYYY-MM-DD`. */
  day: string;
  /** Due instant (all-day items: local noon of the day). */
  at: Date;
  done: boolean;
};

export type AssignmentsWeek = {
  /** False until a calendar named like "Assignments" has events this week. */
  available: boolean;
  items: Assignment[];
  dueToday: number;
  doneToday: number;
  weekTotal: number;
  weekDone: number;
};

const ASSIGNMENTS_CALENDAR = /assignment/i;
const DONE_MARK = /^\s*✓\s*/;
const UNDATED = /^No due date ·/;

/** Local midnight of `day` + `addDays`, as an RFC 3339 instant. */
function midnight(day: string, addDays = 0): string {
  const d = parseDay(day);
  d.setDate(d.getDate() + addDays);
  d.setHours(0, 0, 0, 0);
  return d.toISOString();
}

function toAssignment(e: CalendarEvent): Assignment {
  const day = eventDay(e.startAt, e.allDay ? e.startDay : null);
  return {
    key: `${e.calendarId}:${e.eventId}`,
    title: e.title.replace(DONE_MARK, ""),
    day,
    at: e.allDay ? parseDay(day) : new Date(e.startAt),
    done: DONE_MARK.test(e.title),
  };
}

/**
 * This Monday–Sunday week's assignments, read from the calendar events the
 * integrations module already syncs (no backend of its own). Only visible
 * calendars are returned by `integrations_events`, so a hidden Assignments
 * calendar reads as unavailable.
 */
export function useAssignmentsWeek(day: string): AssignmentsWeek {
  const monday = mondayOf(day);
  const events = useEvents(midnight(monday), midnight(monday, 7));
  return useMemo(() => {
    const items = dedupeEvents(events.data ?? [])
      .filter((e) => ASSIGNMENTS_CALENDAR.test(e.calendarName) && !UNDATED.test(e.title))
      .map(toAssignment)
      .sort((a, b) => a.at.getTime() - b.at.getTime());
    const today = items.filter((a) => a.day === day);
    return {
      available: items.length > 0,
      items,
      dueToday: today.length,
      doneToday: today.filter((a) => a.done).length,
      weekTotal: items.length,
      weekDone: items.filter((a) => a.done).length,
    };
  }, [events.data, day]);
}
