// Run with: node --experimental-strip-types --test src/modules/agents/schedules/labels.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { from12h, outcomeLabel, outcomeTone, specLabel, specProblem, timeLabel, to12h, whenLabel, withKind } from "./labels.ts";

test("12 AM is midnight and 12 PM is noon", () => {
  assert.deepEqual(to12h(0), { hour: 12, minute: 0, pm: false });
  assert.deepEqual(to12h(720), { hour: 12, minute: 0, pm: true });
  assert.deepEqual(to12h(13 * 60 + 5), { hour: 1, minute: 5, pm: true });
  assert.deepEqual(to12h(23 * 60 + 59), { hour: 11, minute: 59, pm: true });
  assert.equal(from12h({ hour: 12, minute: 0, pm: false }), 0);
  assert.equal(from12h({ hour: 12, minute: 30, pm: true }), 750);
  assert.equal(from12h({ hour: 9, minute: 15, pm: false }), 555);
  for (let at = 0; at < 1440; at += 7) assert.equal(from12h(to12h(at)), at);
});

test("time labels", () => {
  assert.equal(timeLabel(0), "12:00 AM");
  assert.equal(timeLabel(9 * 60 + 5), "9:05 AM");
  assert.equal(timeLabel(12 * 60), "12:00 PM");
  assert.equal(timeLabel(18 * 60 + 30), "6:30 PM");
});

test("schedule labels", () => {
  assert.equal(specLabel({ kind: "daily", at: 540 }), "Every day at 9:00 AM");
  assert.equal(specLabel({ kind: "weekdays", at: 0 }), "Weekdays at 12:00 AM");
  assert.equal(specLabel({ kind: "mondays", at: 17 * 60 }), "Every Monday at 5:00 PM");
  assert.equal(specLabel({ kind: "every_hours", hours: 1 }), "Every hour");
  assert.equal(specLabel({ kind: "every_hours", hours: 6 }), "Every 6 hours");
});

test("switching kind keeps the time", () => {
  assert.deepEqual(withKind({ kind: "daily", at: 600 }, "mondays"), { kind: "mondays", at: 600 });
  assert.deepEqual(withKind({ kind: "daily", at: 600 }, "every_hours"), { kind: "every_hours", hours: 6 });
  assert.deepEqual(withKind({ kind: "every_hours", hours: 3 }, "weekdays"), { kind: "weekdays", at: 540 });
});

test("spec problems", () => {
  assert.equal(specProblem({ kind: "daily", at: 1439 }), null);
  assert.ok(specProblem({ kind: "daily", at: 1440 }));
  assert.equal(specProblem({ kind: "every_hours", hours: 24 }), null);
  assert.ok(specProblem({ kind: "every_hours", hours: 0 }));
  assert.ok(specProblem({ kind: "every_hours", hours: 2.5 }));
});

test("when labels in New York, across the fall-back change", () => {
  const tz = "America/New_York";
  const now = new Date("2026-10-31T16:00:00Z"); // Sat Oct 31, 12:00 PM EDT
  assert.equal(whenLabel("2026-10-31T22:30:00Z", now, tz), "Today at 6:30 PM");
  assert.equal(whenLabel("2026-11-01T14:00:00Z", now, tz), "Tomorrow at 9:00 AM"); // EST by then
  assert.equal(whenLabel("2026-10-30T13:00:00Z", now, tz), "Yesterday at 9:00 AM");
  assert.equal(whenLabel("2026-11-02T14:00:00Z", now, tz), "Mon, Nov 2 at 9:00 AM");
  // Just after midnight local is still "tomorrow", not today in UTC terms.
  assert.equal(whenLabel("2026-11-01T04:05:00Z", now, tz), "Tomorrow at 12:05 AM");
});

test("when labels in Bangkok", () => {
  const tz = "Asia/Bangkok";
  const now = new Date("2026-11-28T20:00:00Z"); // Sun Nov 29, 3:00 AM
  assert.equal(whenLabel("2026-11-29T02:00:00Z", now, tz), "Today at 9:00 AM");
  assert.equal(whenLabel("2026-11-28T16:59:00Z", now, tz), "Yesterday at 11:59 PM");
  assert.equal(whenLabel("2026-11-30T05:00:00Z", now, tz), "Tomorrow at 12:00 PM");
  assert.equal(whenLabel("2026-12-01T05:00:00Z", now, tz), "Tue, Dec 1 at 12:00 PM");
  assert.equal(whenLabel("not a date", now, tz), "");
});

test("outcomes", () => {
  assert.equal(outcomeLabel("started"), "Started a new thread");
  assert.equal(outcomeLabel(null), "");
  assert.equal(outcomeLabel("weird"), "");
  assert.equal(outcomeTone("failed"), "bad");
  assert.equal(outcomeTone("skipped"), "muted");
  assert.equal(outcomeTone("sent"), "ok");
});
