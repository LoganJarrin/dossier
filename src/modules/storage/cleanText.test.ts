// Run with: node --experimental-strip-types --test src/modules/storage/cleanText.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { defaultSelection, isRunnable, resultSentence, runnableSelected } from "./cleanText.ts";

const gb = (n: number) => `${(n / 1e9).toFixed(1)} GB`;
const recs = [
  { id: "npm_cache", tier: "safe" as const, action: "command" },
  { id: "xcode_derived", tier: "safe" as const, action: "trash" },
  { id: "ai_models", tier: "review" as const, action: "manual" },
  { id: "old_downloads", tier: "review" as const, action: "trash" },
];

test("review and manual items start unticked", () => {
  assert.deepEqual([...defaultSelection(recs)], ["npm_cache", "xcode_derived"]);
  assert.equal(isRunnable(recs[2]), false);
});

test("a run never includes manual items", () => {
  const chosen = runnableSelected(recs, new Set(["ai_models", "old_downloads", "npm_cache"]));
  assert.deepEqual(chosen.map((r) => r.id), ["npm_cache", "old_downloads"]);
});

test("result sentences", () => {
  assert.deepEqual(resultSentence({ freed: 31.2e9, trashed: 0, items: [{ state: "done" }] }, gb), { title: "Freed 31.2 GB" });
  assert.deepEqual(resultSentence({ freed: 3e9, trashed: 6e9, items: [{ state: "done" }, { state: "failed" }] }, gb), {
    title: "Freed 3.0 GB",
    detail: "6.0 GB more is in the Trash until you empty it. 1 item could not be cleaned.",
  });
  assert.deepEqual(resultSentence({ freed: 0, trashed: 6e9, items: [{ state: "done" }] }, gb), {
    title: "Moved 6.0 GB to the Trash",
    detail: "Empty the Trash to get the space back.",
  });
  assert.equal(resultSentence({ freed: 0, trashed: 0, items: [{ state: "failed" }] }, gb).title, "Nothing was cleaned up");
  assert.equal(resultSentence({ freed: 0, trashed: 0, items: [{ state: "skipped" }] }, gb).title, "Cleanup finished");
});
