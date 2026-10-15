// Run with: node --experimental-strip-types --test src/modules/storage/reclaim.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { chainTo, reclaimState } from "./reclaim.ts";

const recs = ["/h/.npm/_cacache", "/h/Library/Developer/Xcode/DerivedData"];

test("full, partial and none", () => {
  assert.equal(reclaimState({ path: "/h/.npm/_cacache" }, recs), "full");
  assert.equal(reclaimState({ path: "/h/.npm/_cacache/content-v2" }, recs), "full");
  assert.equal(reclaimState({ path: "/h/.npm" }, recs), "partial");
  assert.equal(reclaimState({ path: "/h/Library" }, recs), "partial");
  assert.equal(reclaimState({ path: "/h/.npmrc" }, recs), "none", "component-wise, not prefix");
  assert.equal(reclaimState({ path: "/h/Documents" }, recs), "none");
});

test("Other buckets are never whole folders", () => {
  assert.equal(reclaimState({ path: "/h/.npm/_cacache", other: true }, recs), "none");
  assert.equal(reclaimState({ path: "/h/.npm", other: true }, recs), "partial");
});

test("chainTo walks down by path", () => {
  const leaf = { path: "/h/a/b", children: [] };
  const a = { path: "/h/a", children: [{ path: "/h/a", other: true }, leaf] };
  const root = { path: "/h", children: [a] };
  assert.deepEqual(chainTo(root, "/h/a/b").map((n) => n.path), ["/h", "/h/a", "/h/a/b"]);
  assert.deepEqual(chainTo(root, "/h/zzz").map((n) => n.path), ["/h"]);
});
