// Run with: node --experimental-strip-types --test src/modules/agents/files/logic.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { ancestors, baseName, childrenIndex, gutter, parentOf, toggle, visibleRows, type Entry } from "./logic.ts";

const entries: Entry[] = [
  { path: "README.md", kind: "file" },
  { path: "src", kind: "dir" },
  { path: "src/main.rs", kind: "file" },
  { path: "src/lib", kind: "dir" },
  { path: "src/lib/a10.rs", kind: "file" },
  { path: "src/lib/a2.rs", kind: "file" },
  { path: "assets", kind: "dir" },
  { path: "link", kind: "symlink" },
];

test("paths", () => {
  assert.equal(baseName("src/lib/a.rs"), "a.rs");
  assert.equal(baseName("README.md"), "README.md");
  assert.equal(parentOf("src/lib/a.rs"), "src/lib");
  assert.equal(parentOf("README.md"), "");
  assert.deepEqual(ancestors("src/lib/a.rs"), ["src", "src/lib"]);
  assert.deepEqual(ancestors("README.md"), []);
});

test("collapsed tree shows the root, folders first", () => {
  const rows = visibleRows(childrenIndex(entries), new Set());
  assert.deepEqual(rows.map((r) => r.entry.path), ["assets", "src", "link", "README.md"]);
  assert.ok(rows.every((r) => r.depth === 0));
});

test("expanding folders shows their children in natural order", () => {
  const rows = visibleRows(childrenIndex(entries), new Set(["src", "src/lib"]));
  assert.deepEqual(
    rows.map((r) => [r.entry.path, r.depth]),
    [["assets", 0], ["src", 0], ["src/lib", 1], ["src/lib/a2.rs", 2], ["src/lib/a10.rs", 2], ["src/main.rs", 1], ["link", 0], ["README.md", 0]],
  );
  const onlyInner = visibleRows(childrenIndex(entries), new Set(["src/lib"]));
  assert.ok(!onlyInner.some((r) => r.entry.path.startsWith("src/lib/")), "a collapsed parent hides expanded children");
});

test("toggle", () => {
  const a = toggle(new Set(), "src");
  assert.ok(a.has("src"));
  assert.ok(!toggle(a, "src").has("src"));
});

test("gutter", () => {
  assert.equal(gutter(""), "1");
  assert.equal(gutter("a"), "1");
  assert.equal(gutter("a\nb\n"), "1\n2");
  assert.equal(gutter("a\nb"), "1\n2");
  assert.equal(gutter("a\n\nb"), "1\n2\n3");
});
