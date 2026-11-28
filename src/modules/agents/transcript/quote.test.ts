// Run with: node --experimental-strip-types --test src/modules/agents/transcript/quote.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { appendQuote } from "./quote.ts";

test("a quote becomes a block quote and a blank line", () => {
  assert.equal(appendQuote("", "  use pnpm  "), "> use pnpm\n\n");
  assert.equal(appendQuote("", "one\n\ntwo"), "> one\n>\n> two\n\n");
});

test("a quote goes after the draft, separated by a blank line", () => {
  assert.equal(appendQuote("Why?", "x"), "Why?\n\n> x\n\n");
  assert.equal(appendQuote("Why?\n", "x"), "Why?\n\n> x\n\n");
  assert.equal(appendQuote("> a\n\n", "b"), "> a\n\n> b\n\n");
});

test("an empty selection changes nothing", () => {
  assert.equal(appendQuote("draft", "   "), "draft");
});
