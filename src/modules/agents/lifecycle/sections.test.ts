// Run with: node --experimental-strip-types --test src/modules/agents/lifecycle/sections.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { sectionOf, splitSections, wokeUp } from "./sections.ts";

const now = new Date("2026-11-29T20:00:00Z");
const t = (id: string, f: Partial<{ settledAt: string; snoozedUntil: string; wokeAt: string }> = {}) => ({
  id,
  settledAt: f.settledAt ?? null,
  snoozedUntil: f.snoozedUntil ?? null,
  wokeAt: f.wokeAt ?? null,
});

test("snoozed until its time, then settled or active", () => {
  assert.equal(sectionOf(t("a"), now), "active");
  assert.equal(sectionOf(t("a", { settledAt: "2026-11-29T10:00:00.000Z" }), now), "settled");
  assert.equal(sectionOf(t("a", { snoozedUntil: "2026-11-29T21:00:00.000Z" }), now), "snoozed");
  assert.equal(sectionOf(t("a", { snoozedUntil: "2026-11-29T20:00:00.000Z" }), now), "active", "due now: back before the wake job runs");
});

test("sections keep the list order; snoozed sort by wake time", () => {
  const s = splitSections(
    [t("a"), t("b", { snoozedUntil: "2026-11-30T13:00:00.000Z" }), t("c", { settledAt: "x" }), t("d", { snoozedUntil: "2026-11-29T21:00:00.000Z" }), t("e")],
    now,
  );
  assert.deepEqual(s.active.map((x) => x.id), ["a", "e"]);
  assert.deepEqual(s.snoozed.map((x) => x.id), ["d", "b"]);
  assert.deepEqual(s.settled.map((x) => x.id), ["c"]);
});

test("the woke marker shows only on an active thread", () => {
  assert.equal(wokeUp(t("a", { wokeAt: "2026-11-29T19:00:00.000Z" }), now), true);
  assert.equal(wokeUp(t("a"), now), false);
  assert.equal(wokeUp(t("a", { wokeAt: "x", snoozedUntil: "2026-11-30T00:00:00.000Z" }), now), false);
});
