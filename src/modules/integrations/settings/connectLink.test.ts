// Run with: node --experimental-strip-types --test src/modules/integrations/settings/connectLink.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { SIGN_IN_CANCELLED, isPlausibleEmail, isSignInCancelled, linkExpiryLabel, normalizeLoginHint } from "./connectLink.ts";

test("recognises only the cancelled sign-in error", () => {
  assert.equal(isSignInCancelled({ code: "external", message: SIGN_IN_CANCELLED }), true);
  assert.equal(isSignInCancelled({ code: "external", message: "Google sign-in timed out after 5 minutes." }), false);
  assert.equal(isSignInCancelled(new Error("boom")), false);
  assert.equal(isSignInCancelled(null), false);
  assert.equal(isSignInCancelled("Google sign-in was cancelled."), false);
});

test("login hints are trimmed and lowercased, blank means none", () => {
  assert.equal(normalizeLoginHint("  Me@School.EDU "), "me@school.edu");
  assert.equal(normalizeLoginHint("   "), undefined);
  assert.equal(normalizeLoginHint(""), undefined);
});

test("plausible emails", () => {
  assert.equal(isPlausibleEmail("me@school.edu"), true);
  assert.equal(isPlausibleEmail(" me@school.edu "), true);
  assert.equal(isPlausibleEmail("me"), false);
  assert.equal(isPlausibleEmail("me @school.edu"), false);
  assert.equal(isPlausibleEmail(""), false);
  assert.equal(isPlausibleEmail(`${"a".repeat(250)}@x.co`), false);
});

test("expiry is a 12-hour time", () => {
  assert.equal(linkExpiryLabel(new Date(2026, 9, 20, 16, 30), 300), "4:35 PM");
  assert.equal(linkExpiryLabel(new Date(2026, 9, 20, 11, 58), 300), "12:03 PM");
  assert.equal(linkExpiryLabel(new Date(2026, 9, 20, 23, 57), 300), "12:02 AM");
  assert.equal(linkExpiryLabel(new Date(2026, 9, 20, 9, 5), 0), "9:05 AM");
});
