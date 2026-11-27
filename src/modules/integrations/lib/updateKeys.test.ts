// Run with: node --experimental-strip-types --test src/modules/integrations/lib/updateKeys.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { keysForUpdate } from "./updateKeys.ts";

const roots = (kind: string) => keysForUpdate(kind).map((k) => k.slice(1).join("/"));

test("a calendar or iCal sync refreshes calendar data, not mail or news", () => {
  for (const kind of ["calendar", "ics"]) {
    const got = roots(kind);
    assert.ok(got.includes("events") && got.includes("calendars") && got.includes("ics"));
    assert.ok(!got.some((k) => k.startsWith("mail") || k === "stories" || k.startsWith("digest")));
  }
});

test("mail and news refresh only their own keys", () => {
  assert.ok(roots("mail").includes("digest/mail") && roots("mail").includes("mail-resolve"));
  assert.ok(!roots("mail").includes("events"));
  assert.deepEqual(roots("news").sort(), ["digest/news", "research", "sources", "status", "stories"]);
  assert.deepEqual(roots("appstore").sort(), ["appstore", "status"]);
});

test("accounts and unknown kinds refresh everything", () => {
  assert.deepEqual(keysForUpdate("accounts"), [["integrations"]]);
  assert.deepEqual(keysForUpdate("something-new"), [["integrations"]]);
});
