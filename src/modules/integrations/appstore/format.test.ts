// Run with: node --experimental-strip-types --test src/modules/integrations/appstore/format.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { checkedLabel, issuerIdProblem, keyIdProblem, pemProblem } from "./format.ts";

test("issuer ids must be UUIDs", () => {
  assert.equal(issuerIdProblem("57246542-96fe-1a63-e053-0824d011072a"), null);
  assert.equal(issuerIdProblem(" 57246542-96FE-1A63-E053-0824D011072A "), null);
  assert.notEqual(issuerIdProblem("57246542-96fe-1a63-e053"), null);
  assert.notEqual(issuerIdProblem(""), null);
});

test("key ids are 10 letters and digits", () => {
  assert.equal(keyIdProblem("2X9R4HXF34"), null);
  assert.equal(keyIdProblem("2x9r4hxf34"), null);
  assert.notEqual(keyIdProblem("2X9R4HXF3"), null);
  assert.notEqual(keyIdProblem("AuthKey_2X9R4HXF34"), null);
});

test("pasted keys need both PEM markers", () => {
  assert.equal(pemProblem("-----BEGIN PRIVATE KEY-----\nMIGTAgEA\n-----END PRIVATE KEY-----\n"), null);
  assert.notEqual(pemProblem("MIGTAgEA"), null);
  assert.notEqual(pemProblem("-----BEGIN EC PRIVATE KEY-----\nx\n-----END EC PRIVATE KEY-----"), null);
});

test("checked times are 12-hour and relative to today", () => {
  const now = new Date(2026, 9, 13, 18, 0);
  assert.equal(checkedLabel(new Date(2026, 9, 13, 16, 5).toISOString(), now), "today at 4:05 PM");
  assert.equal(checkedLabel(new Date(2026, 9, 12, 9, 30).toISOString(), now), "yesterday at 9:30 AM");
  assert.equal(checkedLabel(new Date(2026, 9, 1, 0, 15).toISOString(), now), "Oct 1 at 12:15 AM");
  assert.equal(checkedLabel(null, now), null);
  assert.equal(checkedLabel("not a date", now), null);
});
