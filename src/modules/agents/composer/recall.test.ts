// Run with: node --experimental-strip-types --test src/modules/agents/composer/recall.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { promptHistory, recallStep } from "./recall.ts";

test("history takes a loaded run's user messages and an unloaded run's prompt, oldest first", () => {
  const h = promptHistory([
    { prompt: "first", items: undefined },
    { prompt: "second", items: [{ kind: "user_message", text: "second" }, { kind: "assistant_text", text: "ok" }, { kind: "user_message", text: " steer " }] },
    { prompt: "third", items: [] },
  ]);
  assert.deepEqual(h, ["first", "second", "steer", "third"]);
});

test("repeats in a row and blank prompts are dropped", () => {
  assert.deepEqual(promptHistory([{ prompt: "a" }, { prompt: "a" }, { prompt: "  " }, { prompt: "b" }, { prompt: "a" }]), ["a", "b", "a"]);
});

test("↑ in an empty box starts at the newest and stops at the oldest", () => {
  const h = ["one", "two", "three"];
  let s = recallStep(h, null, "", "up");
  assert.deepEqual(s, { cursor: 2, text: "three" });
  s = recallStep(h, s!.cursor, s!.text, "up");
  assert.deepEqual(s, { cursor: 1, text: "two" });
  s = recallStep(h, s!.cursor, s!.text, "up");
  s = recallStep(h, s!.cursor, s!.text, "up");
  assert.deepEqual(s, { cursor: 0, text: "one" });
});

test("↓ moves toward the newest and past it back to empty", () => {
  const h = ["one", "two"];
  let s = recallStep(h, 0, "one", "down");
  assert.deepEqual(s, { cursor: 1, text: "two" });
  s = recallStep(h, s!.cursor, s!.text, "down");
  assert.deepEqual(s, { cursor: null, text: "" });
  assert.equal(recallStep(h, null, "", "down"), null, "↓ while not recalling is the caret's");
});

test("a typed draft or an edited recall is left alone", () => {
  const h = ["one", "two"];
  assert.equal(recallStep(h, null, "draft", "up"), null);
  assert.equal(recallStep(h, 1, "two!", "up"), null, "editing exits recall");
  assert.equal(recallStep([], null, "", "up"), null);
});
