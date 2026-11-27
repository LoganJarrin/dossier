// Run with: node --experimental-strip-types --test src/modules/study/liveKeys.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { studyKeyFedBy } from "./liveKeys.ts";

test("calendar and iCal syncs refresh the views built from the school calendar", () => {
  for (const kind of ["calendar", "ics"]) {
    assert.ok(studyKeyFedBy(kind, ["study", "today", "2026-11-27"]));
    assert.ok(studyKeyFedBy(kind, ["study", "calendar", "a", "b", "c"]));
    assert.ok(!studyKeyFedBy(kind, ["study", "sat", "2026-11-27", null]));
    assert.ok(!studyKeyFedBy(kind, ["study", "google-accounts"]));
  }
});

test("account changes also refresh the account views; mail and news refresh nothing", () => {
  assert.ok(studyKeyFedBy("accounts", ["study", "gcal"]));
  assert.ok(studyKeyFedBy("accounts", ["study", "week", "2026-11-23"]));
  assert.ok(!studyKeyFedBy("mail", ["study", "today", "2026-11-27"]));
  assert.ok(!studyKeyFedBy("news", ["study", "today", "2026-11-27"]));
  assert.ok(!studyKeyFedBy("calendar", ["workouts", "today"]));
  assert.ok(!studyKeyFedBy("accounts", ["study", "content", "2026-11-27"]));
});

test("a key this does not know refreshes on calendar syncs", () => {
  assert.ok(studyKeyFedBy("calendar", ["study", "something-new"]));
});
