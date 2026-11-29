// Run with: node --experimental-strip-types --test src/modules/agents/diff/patch.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { findInDiff, initialOpen, parsePatch, splitRows, type PatchFile } from "./patch.ts";
import { DEFAULT_DIFF_SETTINGS, parseDiffSettings } from "./settings.ts";

const patch = (body: string) => `diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,3 +1,3 @@\n${body}`;
const file = (path: string, body: string, oldPath: string | null = null): PatchFile => ({ path, oldPath, patch: patch(body) });

test("parsePatch numbers rows from the hunk header", () => {
  const rows = parsePatch(patch(" keep\n-old\n+new\n\\ No newline at end of file\n"));
  assert.deepEqual(rows.map((r) => [r.kind, r.oldNo, r.newNo, r.text]), [
    ["hunk", null, null, "@@ -1,3 +1,3 @@"],
    ["ctx", 1, 1, "keep"],
    ["del", 2, null, "old"],
    ["add", null, 2, "new"],
    ["meta", null, null, "\\ No newline at end of file"],
  ]);
});

test("findInDiff matches paths and lines case-insensitively, in file then row order", () => {
  const files = [
    file("src/Parser.ts", " const a = 1;\n-parse(old)\n+PARSE(new)\n"),
    file("README.md", " nothing here\n"),
    file("src/new.ts", "+x\n", "src/parser-old.ts"),
  ];
  assert.deepEqual(findInDiff(files, "parse"), [
    { file: "src/Parser.ts", row: null },
    { file: "src/Parser.ts", row: 2 },
    { file: "src/Parser.ts", row: 3 },
    { file: "src/new.ts", row: null },
  ]);
  assert.deepEqual(findInDiff(files, "NOTHING"), [{ file: "README.md", row: 1 }]);
});

test("findInDiff skips hunk headers and finds nothing for a blank query", () => {
  const files = [file("a.ts", " x\n")];
  assert.deepEqual(findInDiff(files, "@@"), []);
  assert.deepEqual(findInDiff(files, "   "), []);
  assert.deepEqual(findInDiff([], "x"), []);
});

test("splitRows pairs deletions with the additions after them", () => {
  const rows = parsePatch(patch(" a\n-b\n-c\n+B\n d\n+e\n"));
  assert.deepEqual(splitRows(rows), [
    { full: 0, left: null, right: null },
    { full: null, left: 1, right: 1 },
    { full: null, left: 2, right: 4 },
    { full: null, left: 3, right: null },
    { full: null, left: 5, right: 5 },
    { full: null, left: null, right: 6 },
  ]);
});

test("initialOpen: none when collapsed, otherwise files until the row budget", () => {
  const files = [file("a", " 1\n 2\n"), file("b", " 1\n"), file("c", " 1\n")];
  assert.deepEqual([...initialOpen(files, true)], []);
  assert.deepEqual([...initialOpen(files, false)], ["a", "b", "c"]);
  assert.deepEqual([...initialOpen(files, false, 8)], ["a"], "the first file always opens");
});

test("diff settings fall back to today's defaults", () => {
  assert.deepEqual(parseDiffSettings(null), DEFAULT_DIFF_SETTINGS);
  assert.deepEqual(parseDiffSettings("not json"), DEFAULT_DIFF_SETTINGS);
  assert.deepEqual(parseDiffSettings("[1]"), DEFAULT_DIFF_SETTINGS);
  assert.deepEqual(parseDiffSettings('{"layout":"split","ignoreWhitespace":true,"collapsed":"yes"}'), { layout: "split", ignoreWhitespace: true, collapsed: false });
  assert.equal(DEFAULT_DIFF_SETTINGS.layout, "unified");
});
