// Run with: node --experimental-strip-types --test src/modules/agents/preview/logic.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { AFTER_PUSH_MS, POLL_MS, builtLabel, canPush, isStale, pollInterval, shortSha, type PreviewStatus } from "./logic.ts";

const base: PreviewStatus = {
  threadId: "t",
  available: true,
  state: "ready",
  url: "https://x.vercel.app",
  logUrl: null,
  sha: "a".repeat(40),
  headSha: "a".repeat(40),
  atHead: true,
  pushed: true,
  ahead: 0,
  environment: "Preview",
  builtAt: "2026-10-20T16:30:00Z",
  checkedAt: "2026-10-20T16:31:00Z",
  reason: null,
};
const s = (over: Partial<PreviewStatus>): PreviewStatus => ({ ...base, ...over });

test("polls while building and briefly after a push", () => {
  const now = 1_000_000;
  assert.equal(pollInterval(undefined, null, now), false);
  assert.equal(pollInterval(s({ available: false, state: "building" }), null, now), false);
  assert.equal(pollInterval(s({ state: "building" }), null, now), POLL_MS);
  assert.equal(pollInterval(s({ state: "ready" }), null, now), false);
  assert.equal(pollInterval(s({ state: "none" }), now - 1000, now), POLL_MS);
  assert.equal(pollInterval(s({ state: "ready", atHead: false }), now - 1000, now), POLL_MS);
  assert.equal(pollInterval(s({ state: "none" }), now - AFTER_PUSH_MS - 1, now), false);
  assert.equal(pollInterval(s({ state: "failed" }), now - 1000, now), false);
});

test("stale only when ready and behind HEAD", () => {
  assert.equal(isStale(base), false);
  assert.equal(isStale(s({ atHead: false, headSha: "b".repeat(40) })), true);
  assert.equal(isStale(s({ state: "building", atHead: false })), false);
  assert.equal(isStale(s({ atHead: false, headSha: null })), false);
});

test("push is offered when not pushed or ahead", () => {
  assert.equal(canPush(base), false);
  assert.equal(canPush(s({ pushed: false, state: "not_pushed" })), true);
  assert.equal(canPush(s({ ahead: 2 })), true);
  assert.equal(canPush(s({ available: false, pushed: false })), false);
});

test("built time is US 12-hour", () => {
  const built = new Date(2026, 9, 20, 16, 5);
  assert.equal(builtLabel(built.toISOString(), new Date(2026, 9, 20, 18, 0)), "4:05 PM");
  assert.equal(builtLabel(built.toISOString(), new Date(2026, 9, 22, 9, 0)), "Oct 20, 4:05 PM");
  assert.equal(builtLabel(null, new Date()), "");
  assert.equal(builtLabel("nope", new Date()), "");
});

test("short sha", () => {
  assert.equal(shortSha("0123456789abcdef"), "0123456");
  assert.equal(shortSha(null), "");
});
