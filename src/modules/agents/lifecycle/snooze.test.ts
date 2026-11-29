// Run with: node --experimental-strip-types --test src/modules/agents/lifecycle/snooze.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { clockLabel, fromWall, parseCustom, snoozePresets, toLocalInput, wakeLabel, wallTime } from "./snooze.ts";

const NY = "America/New_York";
const TOKYO = "Asia/Tokyo";
const iso = (d: Date) => d.toISOString();
const byId = (now: string, tz: string) => Object.fromEntries(snoozePresets(new Date(now), tz).map((p) => [p.id, p]));

test("12-hour clock labels", () => {
  assert.equal(clockLabel({ hour: 0, minute: 5 }), "12:05 AM");
  assert.equal(clockLabel({ hour: 8, minute: 0 }), "8:00 AM");
  assert.equal(clockLabel({ hour: 12, minute: 0 }), "12:00 PM");
  assert.equal(clockLabel({ hour: 20, minute: 0 }), "8:00 PM");
  assert.equal(clockLabel({ hour: 23, minute: 59 }), "11:59 PM");
});

test("Sunday afternoon in New York: an hour, tonight, tomorrow; no separate Monday", () => {
  const p = byId("2026-11-29T20:00:00Z", NY); // Sun 3:00 PM EST
  assert.equal(iso(p.hour.until), "2026-11-29T21:00:00.000Z");
  assert.equal(p.hour.detail, "4:00 PM");
  assert.equal(iso(p.tonight.until), "2026-11-30T01:00:00.000Z");
  assert.equal(p.tonight.detail, "8:00 PM");
  assert.equal(iso(p.tomorrow.until), "2026-11-30T13:00:00.000Z");
  assert.equal(p.tomorrow.detail, "Mon 8:00 AM");
  assert.equal(p.monday, undefined, "next Monday is tomorrow on a Sunday");
  assert.deepEqual(snoozePresets(new Date("2026-11-29T20:00:00Z"), NY).map((x) => x.id), ["hour", "tonight", "tomorrow"]);
});

test("after 8 PM there is no tonight; on a Monday next Monday is a week away", () => {
  const p = byId("2026-12-01T02:00:00Z", NY); // Mon Nov 30, 9:00 PM EST
  assert.equal(p.tonight, undefined);
  assert.equal(iso(p.tomorrow.until), "2026-12-01T13:00:00.000Z");
  assert.equal(p.tomorrow.detail, "Tue 8:00 AM");
  assert.equal(iso(p.monday.until), "2026-12-07T13:00:00.000Z");
  assert.equal(p.monday.detail, "Mon, Dec 7 8:00 AM");
  assert.equal(p.hour.detail, "10:00 PM");
});

test("presets follow the wall clock across the end of DST", () => {
  const p = byId("2026-10-31T14:00:00Z", NY); // Sat 10:00 AM EDT; DST ends Sun Nov 1
  assert.equal(iso(p.tonight.until), "2026-11-01T00:00:00.000Z", "8 PM EDT");
  assert.equal(iso(p.tomorrow.until), "2026-11-01T13:00:00.000Z", "8 AM EST, 25 hours of clock later");
  assert.equal(iso(p.monday.until), "2026-11-02T13:00:00.000Z");
});

test("presets follow the wall clock across the start of DST", () => {
  const p = byId("2026-03-07T17:00:00Z", NY); // Sat noon EST; DST starts Sun Mar 8
  assert.equal(iso(p.tomorrow.until), "2026-03-08T12:00:00.000Z", "8 AM EDT");
  assert.equal(iso(p.monday.until), "2026-03-09T12:00:00.000Z");
  assert.equal(iso(fromWall({ year: 2026, month: 3, day: 8, hour: 1, minute: 30 }, NY)), "2026-03-08T06:30:00.000Z");
});

test("the same instant gives other presets in another time zone", () => {
  const p = byId("2026-11-29T20:00:00Z", TOKYO); // Mon Nov 30, 5:00 AM JST
  assert.equal(iso(p.tonight.until), "2026-11-30T11:00:00.000Z");
  assert.equal(iso(p.tomorrow.until), "2026-11-30T23:00:00.000Z");
  assert.equal(p.tomorrow.detail, "Tue 8:00 AM");
  assert.equal(iso(p.monday.until), "2026-12-06T23:00:00.000Z");
  assert.equal(p.hour.detail, "6:00 AM");
  assert.equal(wallTime(new Date("2026-11-29T20:00:00Z"), TOKYO).weekday, 1);
});

test("wake labels are relative to today", () => {
  const now = new Date("2026-11-29T20:00:00Z"); // Sun 3:00 PM EST
  assert.equal(wakeLabel(new Date("2026-11-30T01:00:00Z"), now, NY), "8:00 PM");
  assert.equal(wakeLabel(new Date("2026-11-30T13:00:00Z"), now, NY), "Tomorrow 8:00 AM");
  assert.equal(wakeLabel(new Date("2026-12-02T13:00:00Z"), now, NY), "Wed 8:00 AM");
  assert.equal(wakeLabel(new Date("2026-12-07T13:00:00Z"), now, NY), "Dec 7, 8:00 AM");
  assert.equal(wakeLabel(new Date("2027-01-04T13:00:00Z"), now, NY), "Jan 4, 2027, 8:00 AM");
});

test("custom times are read on the owner's wall clock and must be in the future", () => {
  const now = new Date("2026-11-29T20:00:00Z");
  assert.equal(iso(parseCustom("2026-12-01T09:30", now, NY)!), "2026-12-01T14:30:00.000Z");
  assert.equal(iso(parseCustom("2026-12-01T09:30", now, TOKYO)!), "2026-12-01T00:30:00.000Z");
  assert.equal(parseCustom("2026-11-29T14:59", now, NY), null, "in the past");
  assert.equal(parseCustom("2026-11-29T15:00", now, NY), null, "now is not later");
  assert.equal(parseCustom("tomorrow", now, NY), null);
  assert.equal(parseCustom("2026-13-01T09:00", now, NY), null);
  assert.equal(toLocalInput(new Date("2026-12-01T14:30:00Z"), NY), "2026-12-01T09:30");
});
