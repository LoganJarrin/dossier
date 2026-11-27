// Run with: node --experimental-strip-types --test src/modules/workouts/setWriteKeys.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { setWriteTouches } from "./setWriteKeys.ts";

test("a set refreshes the days and the stats built from sets", () => {
  for (const key of [
    ["workouts", "day", "2026-11-27"],
    ["workouts", "day", "2026-11-30"],
    ["workouts", "overview", "2026-11-27"],
    ["workouts", "strength", "2026-11-27"],
    ["workouts", "consistency", "a", "b"],
    ["workouts", "history"],
    ["workouts", "exercise-history", "bench", "2026-11-27"],
    ["workouts", "something-new"],
  ]) {
    assert.ok(setWriteTouches(key), key.join("/"));
  }
});

test("plans, diet, body weight and settings stay cached", () => {
  for (const key of [
    ["workouts", "program", "2026-11-27"],
    ["workouts", "versions"],
    ["workouts", "diets"],
    ["workouts", "saved-foods"],
    ["workouts", "body", "2026-11-27"],
    ["workouts", "settings"],
    ["workouts", "habits"],
    ["workouts", "imports"],
    ["study", "day", "2026-11-27"],
  ]) {
    assert.ok(!setWriteTouches(key), key.join("/"));
  }
});
