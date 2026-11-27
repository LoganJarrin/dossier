// Run with: node --experimental-strip-types --test src/modules/agents/transcript/rows.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { deriveRows, EMPTY_ROWS, rowHolds, subagentCallOf, subagentSteps, visibleRows, type Rows } from "./rows.ts";

interface It { itemId: string; kind: string; text: string | null }
const it = (itemId: string, kind: string, text: string | null = null): It => ({ itemId, kind, text });
const none = EMPTY_ROWS as Rows<It>;
const shape = (r: Rows<It>) => r.rows.map((x) => `${x.type}:${x.items.map((i) => i.itemId).join("+")}`);

test("adjacent tools (TodoWrite too) share a row; thinking neither shows nor splits", () => {
  const r = deriveRows([it("u", "user_message", "hi"), it("t1", "tool"), it("th", "thinking", "hmm"), it("td", "todo_list"), it("t2", "tool"), it("x", "assistant_text", "ok")], none);
  assert.deepEqual(shape(r), ["user:u", "tools:t1+td+t2", "text:x"]);
});

test("adjacent assistant text runs on as one paragraph, as the event fold did", () => {
  const r = deriveRows([it("a", "assistant_text", "Hello "), it("th", "thinking", "…"), it("b", "assistant_text", "world")], none);
  assert.deepEqual(shape(r), ["text:a+b"]);
  assert.equal(r.rows[0].type === "text" && r.rows[0].text, "Hello world");
});

test("notes, results and user messages each get their own row and split groups", () => {
  const r = deriveRows([it("t1", "tool"), it("n", "system_note", "Blocked"), it("t2", "tool"), it("r", "result"), it("u1", "user_message"), it("u2", "user_message")], none);
  assert.deepEqual(shape(r), ["tools:t1", "note:n", "tools:t2", "result:r", "user:u1", "user:u2"]);
});

test("rows keyed by their first item; unchanged rows keep their identity", () => {
  const items = [it("u", "user_message", "hi"), it("t1", "tool"), it("t2", "tool")];
  const r1 = deriveRows(items, none);
  assert.deepEqual(r1.rows.map((x) => x.key), ["u", "t1"]);
  const t2done = it("t2", "tool");
  const r2 = deriveRows([items[0], items[1], t2done], r1);
  assert.equal(r2.rows[0], r1.rows[0], "the user row is reused");
  assert.notEqual(r2.rows[1], r1.rows[1], "the tool row with a changed item is rebuilt");
  assert.equal(r2.rows[1].items[1], t2done);
});

test("the same items give back the previous result", () => {
  const items = [it("a", "assistant_text", "x"), it("t", "tool")];
  const r1 = deriveRows(items, none);
  assert.equal(deriveRows(items, r1), r1);
  assert.equal(deriveRows([...items], r1), r1);
});

test("an appended item rebuilds only the last row", () => {
  const items = [it("u", "user_message"), it("t1", "tool")];
  const r1 = deriveRows(items, none);
  const r2 = deriveRows([...items, it("t2", "tool")], r1);
  assert.equal(r2.rows[0], r1.rows[0]);
  assert.deepEqual(shape(r2), ["user:u", "tools:t1+t2"]);
});

interface Vis extends It { status?: string; isError?: boolean; resultBytes?: number | null }
const tool = (itemId: string, state: "running" | "ok" | "error"): Vis => ({ itemId, kind: "tool", text: null, isError: state === "error", resultBytes: state === "running" ? null : 10 });
const vshape = (rows: readonly { type: string; key: string; items: readonly Vis[] }[]) => rows.map((x) => `${x.type}:${x.key}:${x.items.map((i) => i.itemId).join("+")}`);

test("all returns the rows themselves", () => {
  const r = deriveRows<Vis>([it("u", "user_message"), tool("t1", "ok")], EMPTY_ROWS as Rows<Vis>);
  assert.equal(visibleRows(r.rows, "all"), r.rows);
});

test("hide successful keeps running and failed calls, under the group's original key", () => {
  const r = deriveRows<Vis>([it("u", "user_message"), tool("t1", "ok"), tool("t2", "error"), tool("t3", "running"), it("a", "assistant_text", "x"), tool("t4", "ok")], EMPTY_ROWS as Rows<Vis>);
  assert.deepEqual(vshape(visibleRows(r.rows, "hideSuccessful")), ["user:u:u", "tools:t1:t2+t3", "text:a:a"]);
});

test("zen keeps messages, failed calls, warnings and the result; drops init notes and running calls", () => {
  const items: Vis[] = [
    { ...it("n0", "system_note", "Session started"), status: "init" },
    it("u", "user_message", "go"),
    tool("t1", "running"),
    { ...it("n1", "system_note", "Blocked"), status: "path_guard" },
    it("a", "assistant_text", "one"),
    tool("t2", "ok"),
    tool("t3", "error"),
    it("b", "assistant_text", "two"),
    it("r", "result"),
  ];
  const r = deriveRows(items, EMPTY_ROWS as Rows<Vis>);
  assert.deepEqual(vshape(visibleRows(r.rows, "zen")), ["user:u:u", "note:n1:n1", "text:a:a", "tools:t2:t3", "text:b:b", "result:r:r"]);
});

test("an unchanged tools row filters to the same object", () => {
  const r = deriveRows<Vis>([tool("t1", "ok"), tool("t2", "error")], EMPTY_ROWS as Rows<Vis>);
  const a = visibleRows(r.rows, "hideSuccessful");
  const b = visibleRows(r.rows, "hideSuccessful");
  assert.equal(a[0], b[0]);
  assert.notEqual(a[0], r.rows[0]);
});

interface Sub extends It { toolName?: string | null; parentToolUseId?: string | null }
const call = (itemId: string, toolName: string, parentToolUseId: string | null = null): Sub => ({ itemId, kind: "tool", text: null, toolName, parentToolUseId });
const said = (itemId: string, text: string, parentToolUseId: string | null = null): Sub => ({ itemId, kind: "assistant_text", text, parentToolUseId });

test("an ExitPlanMode call is its own plan row and splits tool groups", () => {
  const r = deriveRows<Sub>([call("t1", "Read"), call("p", "ExitPlanMode"), call("t2", "Read")], EMPTY_ROWS as Rows<Sub>);
  assert.deepEqual(shape(r as unknown as Rows<It>), ["tools:t1", "plan:p", "tools:t2"]);
  assert.deepEqual(vshape(visibleRows(r.rows, "zen") as never), ["plan:p:p"], "zen keeps the plan");
});

test("subagent items hang under their Task call and do not split the main flow", () => {
  const items = [
    said("a", "Let me delegate. "),
    call("task", "Task"),
    said("s1", "Searching.", "task"),
    call("s2", "Grep", "task"),
    call("inner", "Agent", "task"),
    call("s3", "Read", "inner"),
    { ...said("th", "hmm", "task"), kind: "thinking" },
    call("t2", "Bash"),
    said("b", "Done."),
  ];
  const r = deriveRows<Sub>(items, EMPTY_ROWS as Rows<Sub>);
  assert.deepEqual(shape(r as unknown as Rows<It>), ["text:a", "tools:task+t2", "text:b"]);
  const tools = r.rows[1];
  assert.ok(tools.type === "tools");
  if (tools.type !== "tools") return;
  assert.deepEqual(subagentSteps(tools.children, "task").map((x) => x.itemId), ["s1", "s2", "inner"], "thinking is not a step");
  assert.deepEqual(subagentSteps(tools.children, "inner").map((x) => x.itemId), ["s3"]);
  assert.ok(rowHolds(tools, "s3") && rowHolds(tools, "t2") && !rowHolds(tools, "b"));
  assert.equal(subagentCallOf(tools.items, tools.children, "s3"), "task");
  assert.equal(subagentCallOf(tools.items, tools.children, "t2"), null);
});

test("a new subagent step rebuilds its Task row; the same items keep it", () => {
  const base = [call("task", "Task"), said("s1", "one", "task")];
  const r1 = deriveRows<Sub>(base, EMPTY_ROWS as Rows<Sub>);
  assert.equal(deriveRows<Sub>([...base], r1), r1);
  const r2 = deriveRows<Sub>([...base, call("s2", "Read", "task")], r1);
  assert.notEqual(r2.rows[0], r1.rows[0]);
  assert.equal(r2.rows.length, 1);
});

test("a subagent step whose Task call is not loaded stays in the main flow", () => {
  const r = deriveRows<Sub>([call("s1", "Read", "older_task"), said("b", "ok")], EMPTY_ROWS as Rows<Sub>);
  assert.deepEqual(shape(r as unknown as Rows<It>), ["tools:s1", "text:b"]);
});
