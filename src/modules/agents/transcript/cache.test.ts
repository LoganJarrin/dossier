// Run with: node --experimental-strip-types --test src/modules/agents/transcript/cache.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { fromPage, patchItem, prependPage, withLive } from "./cache.ts";

interface It { itemId: string; ordinal: number; v?: string }
const it = (itemId: string, ordinal: number, v = "a"): It => ({ itemId, ordinal, v });
const ids = (t: { items: readonly It[] }) => t.items.map((x) => x.itemId);

test("fromPage indexes the page and sets the cursor", () => {
  const t = fromPage([it("a", 1000), it("b", 2000)], true);
  assert.deepEqual(ids(t), ["a", "b"]);
  assert.equal(t.byId.get("b"), 2000);
  assert.equal(t.oldestOrdinal, 1000);
  assert.equal(fromPage<It>([], false).oldestOrdinal, null);
});

test("a new newest item is appended", () => {
  const t = fromPage([it("a", 1000), it("b", 2000)], false);
  const n = patchItem(t, it("c", 3000));
  assert.deepEqual(ids(n), ["a", "b", "c"]);
  assert.equal(n.byId.get("c"), 3000);
  assert.deepEqual(ids(t), ["a", "b"], "the old state is untouched");
  assert.equal(t.byId.has("c"), false);
});

test("a known item is replaced in place; the others keep their identity", () => {
  const a = it("a", 1000);
  const c = it("c", 3000);
  const t = fromPage([a, it("b", 2000), c], false);
  const b2 = it("b", 2000, "done");
  const n = patchItem(t, b2);
  assert.deepEqual(ids(n), ["a", "b", "c"]);
  assert.equal(n.items[1], b2);
  assert.equal(n.items[0], a);
  assert.equal(n.items[2], c);
  assert.equal(n.byId, t.byId, "a replace keeps the index");
  assert.notEqual(n.items, t.items);
});

test("an item between others is inserted in ordinal order", () => {
  const t = fromPage([it("a", 1000), it("c", 3000)], false);
  assert.deepEqual(ids(patchItem(t, it("b", 2001))), ["a", "b", "c"]);
  assert.deepEqual(ids(patchItem(t, it("z", 500))), ["z", "a", "c"], "nothing older is left to load, so it goes first");
  assert.equal(patchItem(t, it("z", 500)).oldestOrdinal, 500);
});

test("several items with the same ordinal keep arrival order and replace the right one", () => {
  let t = fromPage([it("x", 5000)], false);
  t = patchItem(t, it("y", 5000));
  assert.deepEqual(ids(t), ["x", "y"]);
  const y2 = it("y", 5000, "new");
  t = patchItem(t, y2);
  assert.equal(t.items[1], y2);
  assert.equal(t.items[0].v, "a");
});

test("an unknown item older than the window is left for Load earlier while older pages remain", () => {
  const t = fromPage([it("b", 2000)], true);
  const n = patchItem(t, it("a", 1000));
  assert.equal(n, t);
  assert.equal(n.oldestOrdinal, 2000);
});

test("prepend puts an older page in front and moves the cursor", () => {
  const t = fromPage([it("c", 3000), it("d", 4000)], true);
  const n = prependPage(t, 3000, [it("a", 1000), it("b", 2000)], false);
  assert.deepEqual(ids(n), ["a", "b", "c", "d"]);
  assert.equal(n.oldestOrdinal, 1000);
  assert.equal(n.hasMore, false);
  assert.equal(n.byId.get("a"), 1000);
  assert.equal(n.items[2], t.items[0]);
});

test("prepend drops duplicates and rows not older than the cursor", () => {
  const t = fromPage([it("c", 3000)], true);
  const n = prependPage(t, 3000, [it("b", 2000), it("c", 3000), it("e", 5000)], true);
  assert.deepEqual(ids(n), ["b", "c"]);
});

test("prepend is ignored when the window moved since the request", () => {
  const t = fromPage([it("c", 3000)], true);
  assert.equal(prependPage(t, 4000, [it("a", 1000)], false), t);
});

test("an empty older page only clears hasMore", () => {
  const t = fromPage([it("c", 3000)], true);
  const n = prependPage(t, 3000, [], false);
  assert.deepEqual(ids(n), ["c"]);
  assert.equal(n.hasMore, false);
  assert.equal(n.items, t.items);
});

test("live items that landed during the first read are laid over it, live winning", () => {
  const t = fromPage([it("a", 1000), it("b", 2000, "running")], false);
  const n = withLive(t, [it("b", 2000, "done"), it("c", 3000)]);
  assert.deepEqual(ids(n), ["a", "b", "c"]);
  assert.equal(n.items[1].v, "done");
  assert.equal(withLive(t, []), t);
});
