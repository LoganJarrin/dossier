import { test } from "node:test";
import assert from "node:assert/strict";
import { appendedSince, mergeAppended } from "./merge.ts";

const doc = (...ids: string[]) => JSON.stringify(ids.map((id) => ({ id, type: "paragraph" })));
const order = (json: string) => (JSON.parse(json) as { id: string }[]).map((b) => b.id);

test("keeps the open edit and adds blocks appended elsewhere", () => {
  const merged = mergeAppended(doc("a", "b"), doc("a", "b2", "c"), doc("a", "b", "x"));
  assert.deepEqual(order(merged), ["a", "b2", "c", "x"]);
});

test("a block deleted in the open edit stays deleted", () => {
  const merged = mergeAppended(doc("a", "b"), doc("a"), doc("a", "b", "x"));
  assert.deepEqual(order(merged), ["a", "x"]);
});

test("nothing appended leaves the edit as it is", () => {
  const local = doc("a", "c");
  assert.equal(mergeAppended(doc("a"), local, doc("a")), local);
});

test("appendedSince lists only the blocks added elsewhere", () => {
  const added = appendedSince(doc("a"), doc("a", "mine"), doc("a", "x", "y"));
  assert.deepEqual(added.map((b) => b.id), ["x", "y"]);
});
