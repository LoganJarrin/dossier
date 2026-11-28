// Run with: node --experimental-strip-types --test src/modules/agents/transcript/find.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { findHits, splitMatches, wrapIndex, type FindItem } from "./find.ts";

const item = (itemId: string, kind: string, extra: Partial<FindItem> = {}): FindItem => ({ itemId, kind, ...extra });

test("matches user and assistant text and tool names and inputs, case-insensitively, in run order", () => {
  const runs = [
    { runId: 1, items: [item("u", "user_message", { text: "Fix the Parser" }), item("t", "tool", { toolName: "Read", inputJson: '{"file_path":"src/parser.ts"}' }), item("th", "thinking", { text: "parser" })] },
    { runId: 2, items: [item("a", "assistant_text", { text: "The parser is fixed." }), item("g", "tool", { toolName: "Grep", inputJson: '{"pattern":"x"}' })] },
  ];
  assert.deepEqual(findHits(runs, "PARSER"), [{ runId: 1, itemId: "u" }, { runId: 1, itemId: "t" }, { runId: 2, itemId: "a" }]);
  assert.deepEqual(findHits(runs, "grep"), [{ runId: 2, itemId: "g" }]);
});

test("a blank query finds nothing; results and notes are not searched", () => {
  const runs = [{ runId: 1, items: [item("n", "system_note", { text: "hello" }), item("r", "result", { text: "hello" })] }];
  assert.deepEqual(findHits(runs, "   "), []);
  assert.deepEqual(findHits(runs, "hello"), []);
});

test("splitMatches cuts around every occurrence and keeps the original case", () => {
  assert.deepEqual(splitMatches("Foo bar foo", "foo"), [
    { text: "Foo", hit: true },
    { text: " bar ", hit: false },
    { text: "foo", hit: true },
  ]);
  assert.deepEqual(splitMatches("abc", "x"), [{ text: "abc", hit: false }]);
  assert.deepEqual(splitMatches("abc", ""), [{ text: "abc", hit: false }]);
  assert.deepEqual(splitMatches("aaa", "aa"), [{ text: "aa", hit: true }, { text: "a", hit: false }]);
});

test("wrapIndex steps past either end", () => {
  assert.equal(wrapIndex(3, 3), 0);
  assert.equal(wrapIndex(-1, 3), 2);
  assert.equal(wrapIndex(0, 0), -1);
});
