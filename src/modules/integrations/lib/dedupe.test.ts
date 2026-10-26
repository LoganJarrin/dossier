// Run with: node --experimental-strip-types --test src/modules/integrations/lib/dedupe.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import type { CalendarEvent } from "../api.ts";
import { dedupeEvents } from "./dedupe.ts";

function ev(over: Partial<CalendarEvent>): CalendarEvent {
  return {
    source: "google",
    account: "me@students.example.edu",
    calendarId: "primary",
    eventId: Math.random().toString(36).slice(2),
    title: "Tutorial (11)",
    startAt: "2026-10-26T02:05:00Z",
    endAt: "2026-10-26T02:35:00Z",
    allDay: false,
    startDay: null,
    endDay: null,
    location: null,
    meetLink: null,
    attendees: 0,
    status: "confirmed",
    htmlLink: null,
    eventType: null,
    updated: null,
    color: "#888",
    calendarName: "me@students.example.edu",
    ...over,
  };
}

test("an ICS copy of a Google event shows once, as the Google event", () => {
  const google = ev({});
  const ics = ev({ source: "ics", account: "ics", calendarId: "sub", calendarName: "School Calendar" });
  const out = dedupeEvents([ics, google]);
  assert.equal(out.length, 1);
  assert.equal(out[0].source, "google");
  assert.deepEqual(out[0].alsoIn, ["School Calendar"]);
});

test("all-day copies merge by day, and whitespace or case in the title doesn't matter", () => {
  const a = ev({ allDay: true, startDay: "2026-10-26", endDay: "2026-10-27", title: "No due date · AI: Game Jam", calendarName: "Assignments" });
  const b = ev({ ...a, source: "ics", account: "ics", eventId: "x", title: "no due date ·  AI: Game Jam ", calendarName: "Assignments" });
  const out = dedupeEvents([a, b]);
  assert.equal(out.length, 1);
  assert.equal(out[0].alsoIn, undefined, "same calendar name isn't repeated");
});

test("events that differ in time, day or title stay separate", () => {
  const base = ev({});
  const out = dedupeEvents([
    base,
    ev({ startAt: "2026-10-26T03:05:00Z", endAt: "2026-10-26T03:35:00Z" }),
    ev({ title: "Tutorial (12)" }),
    ev({ endAt: "2026-10-26T02:45:00Z" }),
    ev({ allDay: true, startDay: "2026-10-26", endDay: "2026-10-27" }),
  ]);
  assert.equal(out.length, 5);
});

test("keeps the first copy's order and doesn't change its input", () => {
  const first = ev({ title: "A" });
  const second = ev({ title: "B" });
  const copy = ev({ title: "A", source: "ics", calendarName: "Sub" });
  const input = [first, second, copy];
  const out = dedupeEvents(input);
  assert.deepEqual(out.map((e) => e.title), ["A", "B"]);
  assert.deepEqual(out[0].alsoIn, ["Sub"]);
  assert.equal(input.length, 3);
  assert.equal(first.alsoIn, undefined);
});

test("an ICS-only event is kept when no Google copy exists", () => {
  const out = dedupeEvents([ev({ source: "ics", calendarName: "Sub" })]);
  assert.equal(out.length, 1);
  assert.equal(out[0].source, "ics");
});
