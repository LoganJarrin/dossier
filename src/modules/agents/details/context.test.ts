// Run with: node --experimental-strip-types --test src/modules/agents/details/context.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { contextUse, contextWindow, totalTurns } from "./context.ts";

test("the window is 200k unless the model id says 1M", () => {
  assert.equal(contextWindow("claude-opus-5-5"), 200_000);
  assert.equal(contextWindow("claude-opus-5-5[1m]"), 1_000_000);
  assert.equal(contextWindow("claude-fable-5-1-1m"), 1_000_000);
  assert.equal(contextWindow("claude-1m-context"), 1_000_000);
  assert.equal(contextWindow("claude-opus-11m"), 200_000);
  assert.equal(contextWindow(null), 200_000);
});

test("used is input plus cache read and cache creation", () => {
  const u = contextUse({ model: "claude-opus-5-5", inputTokens: 12, cacheReadTokens: 90_000, cacheCreationTokens: 9_988 });
  assert.deepEqual(u, { used: 100_000, window: 200_000, percent: 50 });
  assert.equal(contextUse({ model: null, inputTokens: 500_000, cacheReadTokens: 0, cacheCreationTokens: 0 }, "x[1m]")?.percent, 50);
  assert.equal(contextUse({ model: null, inputTokens: -5, cacheReadTokens: 0, cacheCreationTokens: 0 })?.used, 0);
  assert.equal(contextUse(null), null);
});

test("turns add up over runs", () => {
  assert.equal(totalTurns([{ numTurns: 3 }, { numTurns: null }, { numTurns: 4 }]), 7);
  assert.equal(totalTurns([]), 0);
});
