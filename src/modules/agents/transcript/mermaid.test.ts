// Run with: node --experimental-strip-types --test src/modules/agents/transcript/mermaid.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { splitMermaid } from "./mermaid.ts";

test("text without a mermaid fence is one text segment, unchanged", () => {
  const t = "Plain reply\n```ts\nconst x = 1;\n```";
  assert.deepEqual(splitMermaid(t), [{ type: "text", text: t }]);
});

test("a closed mermaid fence becomes a diagram between the text around it", () => {
  const t = "Here is the flow:\n```mermaid\ngraph TD\n  A-->B\n```\nThat's it.";
  assert.deepEqual(splitMermaid(t), [
    { type: "text", text: "Here is the flow:" },
    { type: "mermaid", code: "graph TD\n  A-->B" },
    { type: "text", text: "That's it." },
  ]);
});

test("a fence still streaming stays text", () => {
  const t = "Flow:\n```mermaid\ngraph TD\n  A-->";
  assert.deepEqual(splitMermaid(t), [{ type: "text", text: t }]);
});

test("two diagrams in a row, with nothing between them", () => {
  const t = "```mermaid\nA\n```\n```mermaid\nB\n```";
  assert.deepEqual(splitMermaid(t), [{ type: "mermaid", code: "A" }, { type: "mermaid", code: "B" }]);
});
