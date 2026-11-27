// Run with: node --experimental-strip-types --test src/modules/home/briefTriggers.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { mutationTouchesBrief, updateTouchesBrief } from "./briefTriggers.ts";

test("study, training and brief-setting writes refresh the brief", () => {
  assert.ok(mutationTouchesBrief(["study"]));
  assert.ok(mutationTouchesBrief(["workouts"]));
  assert.ok(mutationTouchesBrief(["settings", "home.brief"]));
});

test("other writes do not", () => {
  assert.ok(!mutationTouchesBrief(undefined));
  assert.ok(!mutationTouchesBrief(["notes"]));
  assert.ok(!mutationTouchesBrief(["storage"]));
  assert.ok(!mutationTouchesBrief(["settings", "storage.includePrivate"]));
  assert.ok(!mutationTouchesBrief(["integrations"]), "integrations writes arrive as integrations://updated");
});

test("App Store checks leave the brief alone", () => {
  assert.ok(updateTouchesBrief("calendar") && updateTouchesBrief("mail") && updateTouchesBrief("news"));
  assert.ok(!updateTouchesBrief("appstore"));
});
