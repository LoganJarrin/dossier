// Run with: node --experimental-strip-types --test src/modules/agents/terminal/logic.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { addTab, clampHeight, EARLY_CAP, EMPTY, endTab, exitNote, holdEarly, reconcile, removeTab, splitInput } from "./logic.ts";

test("tabs open, close and move the active tab", () => {
  let s = addTab(addTab(addTab(EMPTY, 1), 2), 3);
  assert.deepEqual(s.tabs.map((t) => t.id), [1, 2, 3]);
  assert.equal(s.active, 3);
  s = { ...s, active: 2 };
  s = removeTab(s, 2);
  assert.equal(s.active, 3, "the right neighbour takes over");
  s = removeTab(s, 3);
  assert.equal(s.active, 1, "else the left one");
  s = removeTab(s, 1);
  assert.deepEqual(s, { tabs: [], active: null });
  assert.equal(removeTab(s, 9), s);
  assert.equal(addTab(addTab(EMPTY, 1), 1).tabs.length, 1);
});

test("closing an inactive tab keeps the active one", () => {
  const s = removeTab({ ...addTab(addTab(EMPTY, 1), 2), active: 2 }, 1);
  assert.equal(s.active, 2);
});

test("an ended tab stays until closed", () => {
  const s = endTab(addTab(EMPTY, 1), 1, "The shell exited.");
  assert.equal(s.tabs[0].ended, "The shell exited.");
  assert.equal(endTab(s, 1, "again"), s, "the first note wins");
});

test("reconcile with the backend", () => {
  const s = addTab(addTab(EMPTY, 1), 2);
  const r = reconcile(s, [{ id: 2, live: true }, { id: 5, live: false }, { id: 6, live: true }]);
  assert.deepEqual(r.tabs, [
    { id: 1, ended: "This terminal was closed." },
    { id: 2, ended: null },
    { id: 5, ended: "The shell exited." },
    { id: 6, ended: null },
  ]);
  assert.equal(r.active, 2);
  assert.equal(reconcile(EMPTY, [{ id: 7, live: true }]).active, 7, "a fresh panel picks up the backend's shells");
});

test("exit notes", () => {
  assert.equal(exitNote(0, "exited"), "The shell exited.");
  assert.equal(exitNote(130, "exited"), "The shell exited with code 130.");
  assert.match(exitNote(null, "archived"), /archived/);
});

test("input is split without breaking surrogate pairs", () => {
  assert.deepEqual(splitInput(""), []);
  assert.deepEqual(splitInput("abcdef", 4), ["abcd", "ef"]);
  const crab = "🦀";
  const parts = splitInput("ab" + crab + "cd", 3);
  assert.deepEqual(parts, ["ab", crab + "c", "d"]);
  assert.equal(parts.join(""), "ab" + crab + "cd");
});

test("early output is capped", () => {
  const big = "x".repeat(EARLY_CAP);
  const held = holdEarly(big, "tail");
  assert.equal(held.length, EARLY_CAP);
  assert.ok(held.endsWith("tail"));
});

test("panel height is clamped", () => {
  assert.equal(clampHeight(10, 1000), 140);
  assert.equal(clampHeight(900, 1000), 750);
  assert.equal(clampHeight(300, 1000), 300);
});
