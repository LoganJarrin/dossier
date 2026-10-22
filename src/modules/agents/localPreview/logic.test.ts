// Run with: node --experimental-strip-types --test src/modules/agents/localPreview/logic.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { isActive, isLocalUrl, rowView, type LocalPreviewStatus } from "./logic.ts";

const base: LocalPreviewStatus = {
  threadId: "t1",
  threadTitle: "Landing page",
  phase: "running",
  url: "http://localhost:3100",
  port: 3100,
  command: "pnpm run dev --port 3100",
  startedAt: "2026-10-20T16:30:00Z",
  error: null,
  log: [],
};

test("row view for this thread", () => {
  assert.deepEqual(rowView(base, "t1"), { kind: "running", url: "http://localhost:3100" });
  assert.deepEqual(rowView({ ...base, phase: "installing" }, "t1"), { kind: "busy", label: "Installing dependencies…" });
  assert.deepEqual(rowView({ ...base, phase: "starting", url: null }, "t1"), { kind: "busy", label: "Starting on port 3100…" });
  assert.deepEqual(rowView({ ...base, phase: "failed", error: "no dev script" }, "t1"), { kind: "ended", message: "no dev script", failed: true });
  assert.deepEqual(rowView({ ...base, phase: "stopped" }, "t1"), { kind: "ended", message: "Stopped.", failed: false });
});

test("another thread's preview", () => {
  assert.deepEqual(rowView(base, "t2"), { kind: "other", title: "Landing page" });
  assert.deepEqual(rowView({ ...base, phase: "failed" }, "t2"), { kind: "idle" });
  assert.deepEqual(rowView(undefined, "t2"), { kind: "idle" });
  assert.deepEqual(rowView({ ...base, phase: "idle", threadId: null }, "t1"), { kind: "idle" });
});

test("helpers", () => {
  assert.equal(isActive("starting"), true);
  assert.equal(isActive("stopped"), false);
  assert.equal(isLocalUrl("http://localhost:3100"), true);
  assert.equal(isLocalUrl("http://evil.example:3100"), false);
  assert.equal(isLocalUrl("http://localhost:3100/@x"), false);
});
