// Run with: node --experimental-strip-types --test src/lib/coalescingQueue.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { coalescingQueue } from "./coalescingQueue.ts";

type Patch = { title?: string; body?: string };

/** A writer whose calls resolve only when the test says so. */
function manualWriter() {
  const calls: { key: string; patch: Patch; done: (fail?: boolean) => void }[] = [];
  const write = (key: string, patch: Patch) =>
    new Promise<Patch>((resolve, reject) => {
      calls.push({ key, patch, done: (fail) => (fail ? reject(new Error("boom")) : resolve(patch)) });
    });
  return { calls, write };
}

const tick = () => new Promise((r) => setTimeout(r, 0));

test("writes one at a time per key and coalesces the queued ones", async () => {
  const w = manualWriter();
  const save = coalescingQueue(w.write);
  const p1 = save("a", { body: "1" });
  await tick();
  const p2 = save("a", { body: "2" });
  const p3 = save("a", { title: "T" });
  const p4 = save("a", { body: "3" });
  await tick();
  assert.equal(w.calls.length, 1, "second write waits for the first");
  w.calls[0].done();
  assert.deepEqual(await p1, { body: "1" });
  await tick();
  assert.equal(w.calls.length, 2);
  assert.deepEqual(w.calls[1].patch, { body: "3", title: "T" }, "only the latest body, title kept");
  w.calls[1].done();
  assert.deepEqual(await Promise.all([p2, p3, p4]), [w.calls[1].patch, w.calls[1].patch, w.calls[1].patch]);
});

test("a failed write rejects its callers but the chain continues", async () => {
  const w = manualWriter();
  const save = coalescingQueue(w.write);
  const p1 = save("a", { body: "1" });
  await tick();
  const p2 = save("a", { body: "2" });
  w.calls[0].done(true);
  await assert.rejects(p1, /boom/);
  await tick();
  assert.equal(w.calls.length, 2);
  w.calls[1].done();
  assert.deepEqual(await p2, { body: "2" });
});

test("different keys do not wait on each other", async () => {
  const w = manualWriter();
  const save = coalescingQueue(w.write);
  void save("a", { body: "1" });
  void save("b", { body: "1" });
  await tick();
  assert.deepEqual(w.calls.map((c) => c.key), ["a", "b"]);
});
