// Run with: node --experimental-strip-types --test src/modules/agents/transcript/plan.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { modeAfterPlan, planText, promptForPlan } from "./plan.ts";

test("the plan comes from the call's input, trimmed", () => {
  assert.equal(planText(JSON.stringify({ plan: "\n## Plan\n1. Fix it\n" })), "## Plan\n1. Fix it");
  assert.equal(planText(JSON.stringify({ plan: "   " })), null);
  assert.equal(planText(JSON.stringify({ other: 1 })), null);
  assert.equal(planText(JSON.stringify(["plan"])), null);
  assert.equal(planText("not json"), null);
  assert.equal(planText(null), null);
});

test("leaving Plan mode goes to the default mode, never back to Plan", () => {
  assert.equal(modeAfterPlan("acceptEdits"), "acceptEdits");
  assert.equal(modeAfterPlan("manual"), "manual");
  assert.equal(modeAfterPlan("plan"), "auto");
});

test("a plan card answers the prompt about its own call", () => {
  const pending = [
    { requestId: "a", toolName: "Bash", runId: 1, toolUseId: "p1" },
    { requestId: "b", toolName: "ExitPlanMode", runId: 1, toolUseId: "p2" },
    { requestId: "c", toolName: "ExitPlanMode", runId: 2, toolUseId: null },
  ];
  assert.equal(promptForPlan(pending, 1, "p2")?.requestId, "b");
  assert.equal(promptForPlan(pending, 1, "p1"), undefined, "a Bash prompt is not a plan");
  assert.equal(promptForPlan(pending, 2, "old")?.requestId, "c", "a prompt without a call id matches its run");
  assert.equal(promptForPlan(pending, 3, "x"), undefined);
});
