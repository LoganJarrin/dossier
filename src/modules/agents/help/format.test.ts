// Run with: node --experimental-strip-types --test src/modules/agents/help/format.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { actionLabel, cardMode, orderForThread, paramSummary, readAutoList, statusTone, toggleAuto, type HelpRequest } from "./format.ts";

const base: HelpRequest = {
  id: 1,
  threadId: "t",
  threadTitle: "Deploy",
  repoName: "notes-app",
  runId: 3,
  action: "push_branch",
  reason: "Need a preview",
  details: "",
  paramsJson: "{}",
  status: "pending",
  autoApproved: false,
  note: null,
  result: null,
  createdAt: "2026-10-20T16:30:00Z",
  decidedAt: null,
  finishedAt: null,
  deliveredAt: null,
};

test("card mode follows action and status", () => {
  assert.equal(cardMode(base), "approve");
  assert.equal(cardMode({ ...base, action: "question" }), "answer");
  assert.equal(cardMode({ ...base, action: "manual" }), "manual");
  assert.equal(cardMode({ ...base, status: "running" }), "none");
});

test("labels and tones", () => {
  assert.equal(actionLabel("local_preview"), "Local preview");
  assert.equal(statusTone("pending"), "needs");
  assert.equal(statusTone("running"), "running");
  assert.equal(statusTone("answered"), "done");
  assert.equal(statusTone("declined"), "muted");
});

test("github params are summarised", () => {
  assert.equal(paramSummary({ action: "github_read", paramsJson: '{"api_path":"repos/o/r/pulls"}' }), "gh api repos/o/r/pulls");
  assert.equal(paramSummary({ action: "github_read", paramsJson: '{"run_id":42}' }), "gh run view 42 --log-failed");
  assert.equal(paramSummary({ action: "github_read", paramsJson: "nope" }), null);
  assert.equal(paramSummary({ action: "push_branch", paramsJson: "{}" }), null);
});

test("auto-approve list is filtered and toggled", () => {
  assert.deepEqual(readAutoList(null), ["github_read"]);
  assert.deepEqual(readAutoList(["push_branch", "open_pr", "manual", 3]), ["push_branch"]);
  assert.deepEqual(toggleAuto(["github_read"], "local_preview", true), ["github_read", "local_preview"]);
  assert.deepEqual(toggleAuto(["github_read", "local_preview"], "github_read", false), ["local_preview"]);
});

test("open requests come first", () => {
  const list = [
    { ...base, id: 1, status: "done" as const },
    { ...base, id: 3, status: "pending" as const },
    { ...base, id: 2, status: "running" as const },
    { ...base, id: 4, status: "declined" as const },
  ];
  assert.deepEqual(orderForThread(list).map((r) => r.id), [2, 3, 4, 1]);
});
