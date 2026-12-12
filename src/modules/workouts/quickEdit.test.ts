// Run with: node --experimental-strip-types --test src/modules/workouts/quickEdit.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  describeScheme,
  fullPatch,
  hasLoggedSets,
  minSetsKeepingLogged,
  pastNamesFor,
  planScheme,
  reinsertPlan,
  requireAddedKey,
  swapSuggestions,
} from "./quickEdit.ts";

const cell = (idx: number, weight: number | null, reps: number | null, skipped = false) => ({ idx, weight, reps, skipped });

test("sets can't drop below the last set logged today", () => {
  assert.equal(minSetsKeepingLogged([]), 1);
  assert.equal(minSetsKeepingLogged([cell(0, null, null), cell(1, null, null)]), 1);
  assert.equal(minSetsKeepingLogged([cell(0, 60, 8), cell(1, null, null), cell(2, null, null, true)]), 3);
  assert.equal(minSetsKeepingLogged([cell(0, null, 10), cell(1, null, null)]), 1);
  assert.ok(hasLoggedSets([cell(0, null, null, true)]));
  assert.ok(!hasLoggedSets([cell(0, null, null)]));
});

const prev = { sets: 3, repLow: 8, repHigh: 12, note: "slow eccentric" };

test("a scheme change patches only what changed and undoes to the old values", () => {
  const plan = planScheme(prev, { sets: "4", repLow: "8", repHigh: "10", note: " slow eccentric " }, 1);
  assert.deepEqual(plan, { ok: true, patch: { sets: 4, repHigh: 10 }, undo: { sets: 3, repHigh: 12 } });
  const cleared = planScheme(prev, { sets: "3", repLow: "8", repHigh: "12", note: "" }, 1);
  assert.deepEqual(cleared, { ok: true, patch: { note: "" }, undo: { note: "slow eccentric" } });
  assert.deepEqual(planScheme(prev, { sets: "3", repLow: "8", repHigh: "12", note: "slow eccentric" }, 1), { ok: true, patch: {}, undo: {} });
});

test("a scheme change refuses bad numbers and keeps logged sets", () => {
  const f = (sets: string, repLow: string, repHigh: string, min = 1) => planScheme(prev, { sets, repLow, repHigh, note: "" }, min);
  assert.equal(f("2.5", "8", "12").ok, false);
  assert.equal(f("", "8", "12").ok, false);
  assert.equal(f("0", "8", "12").ok, false);
  assert.equal(f("21", "8", "12").ok, false);
  assert.equal(f("3", "12", "8").ok, false);
  assert.equal(f("3", "8", "101").ok, false);
  const kept = f("2", "8", "12", 3);
  assert.equal(kept.ok, false);
  assert.match(kept.ok ? "" : kept.error, /3 sets are logged/);
  assert.equal(f("3", "5", "5").ok, true);
});

test("schemes read like the card", () => {
  assert.equal(describeScheme({ sets: 3, repLow: 8, repHigh: 12 }), "3×8–12");
  assert.equal(describeScheme({ sets: 5, repLow: 5, repHigh: 5 }), "5×5");
});

test("swap suggestions: variants, then past names, then extras, without repeats or the shown name", () => {
  const got = swapSuggestions({
    shown: "Incline DB press",
    variants: ["Incline machine press", " incline db press "],
    pastNames: ["Incline DB press", "Incline barbell press", "incline  machine press"],
    extra: ["Flat DB press", null, "", "Incline barbell press"],
  });
  assert.deepEqual(got, ["Incline machine press", "Incline barbell press", "Flat DB press"]);
  assert.equal(swapSuggestions({ shown: "", variants: ["a", "b", "c"], pastNames: [], limit: 2 }).length, 2);
});

const program = (...ids: [string, string][]) => ({ days: [{ id: "mon", exercises: ids.map(([id, name]) => ({ id, name })) }] });

test("past names come newest first and once each", () => {
  const v1 = program(["mon-a", "Bench"], ["mon-b", "Row"]);
  const v2 = program(["mon-a", "DB bench"]);
  const v3 = program(["mon-a", "Bench"]);
  assert.deepEqual(pastNamesFor([v1, undefined, v2, v3], "mon", "mon-a"), ["Bench", "DB bench"]);
  assert.deepEqual(pastNamesFor([v1], "tue", "mon-a"), []);
});

test("an add's returned key is used as is, and a missing one is an error", () => {
  assert.equal(requireAddedKey("mon-x1"), "mon-x1");
  assert.throws(() => requireAddedKey(null), /didn't show up/);
  assert.throws(() => requireAddedKey(undefined), /didn't show up/);
  assert.throws(() => requireAddedKey(""), /didn't show up/);
});

test("a full patch copies every setting and clears a missing note", () => {
  const variants = ["Smith press"];
  const ex = { id: "mon-a", name: "Bench", sets: 4, repLow: 6, repHigh: 8, mode: "bw_plus", muscle: "chest", note: null, variants, pattern: "press" };
  const p = fullPatch(ex);
  assert.deepEqual(p, { name: "Bench", sets: 4, repLow: 6, repHigh: 8, mode: "bw_plus", muscle: "chest", note: "", variants: ["Smith press"] });
  assert.notEqual(p.variants, variants);
  assert.equal(fullPatch({ ...ex, note: "slow", muscle: null }).note, "slow");
});

test("a removed exercise goes back in its slot", () => {
  assert.deepEqual(reinsertPlan(["a", "b", "c"], "b"), { afterKey: "a", moveUp: false });
  assert.deepEqual(reinsertPlan(["a", "b", "c"], "c"), { afterKey: "b", moveUp: false });
  assert.deepEqual(reinsertPlan(["a", "b", "c"], "a"), { afterKey: "b", moveUp: true });
  assert.deepEqual(reinsertPlan(["a"], "a"), { afterKey: null, moveUp: false });
  assert.deepEqual(reinsertPlan(["a", "b"], "zz"), { afterKey: "b", moveUp: false });
});
