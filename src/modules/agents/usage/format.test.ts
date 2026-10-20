// Run with: node --experimental-strip-types --test src/modules/agents/usage/format.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { change, dayRange, formatDuration, formatEstimate, formatTokens, toHours } from "./format.ts";

test("durations read as hours and minutes", () => {
  assert.equal(formatDuration(12_000_000), "3 h 20 min");
  assert.equal(formatDuration(2 * 3_600_000), "2 h");
  assert.equal(formatDuration(2_700_000), "45 min");
  assert.equal(formatDuration(20_000), "<1 min");
  assert.equal(formatDuration(0), "0 min");
  assert.equal(formatDuration(null), "0 min");
  assert.equal(formatDuration(3_570_000), "1 h", "59.5 minutes rounds up to the hour");
});

test("tokens are compact", () => {
  assert.equal(formatTokens(980), "980");
  assert.equal(formatTokens(12_400), "12.4k");
  assert.equal(formatTokens(12_000), "12k");
  assert.equal(formatTokens(250_000), "250k");
  assert.equal(formatTokens(3_250_000), "3.3M");
  assert.equal(formatTokens(0), "0");
  assert.equal(formatTokens(undefined), "0");
});

test("estimates are marked approximate", () => {
  assert.equal(formatEstimate(4.2), "≈ $4.20");
  assert.equal(formatEstimate(0.004), "≈ <$0.01");
  assert.equal(formatEstimate(250), "≈ $250");
  assert.equal(formatEstimate(null), "–");
});

test("change against the previous window", () => {
  assert.deepEqual(change(150, 100), { trend: "up", label: "+50%" });
  assert.deepEqual(change(60, 100), { trend: "down", label: "−40%" });
  assert.deepEqual(change(100, 100), { trend: "flat", label: "same" });
  assert.deepEqual(change(5, 0), { trend: "new", label: "new" });
  assert.deepEqual(change(0, 0), { trend: "none", label: "" });
  assert.deepEqual(change(5, null), { trend: "none", label: "" });
});

test("day ranges use US month names", () => {
  assert.equal(dayRange("2026-10-05", "2026-10-11"), "Oct 5 – 11, 2026");
  assert.equal(dayRange("2026-09-21", "2026-10-20"), "Sep 21 – Oct 20, 2026");
  assert.equal(dayRange("2026-12-28", "2027-01-03"), "Dec 28, 2026 – Jan 3, 2027");
  assert.equal(dayRange(null, null), "All time");
});

test("hours for the chart", () => {
  assert.equal(toHours(12_000_000), 3.3);
  assert.equal(toHours(0), 0);
});
