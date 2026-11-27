/**
 * Transcript items → the rows the transcript draws. Adjacent tool calls
 * (TodoWrite included) share one "Worked · …" row and adjacent assistant
 * text runs on as one paragraph; thinking is not shown and does not split
 * either. An ExitPlanMode call is its own plan row. Items a subagent made
 * (`parentToolUseId` set to a loaded Task/Agent call) leave the main flow
 * and hang under that call as the tools row's `children`. A row whose items
 * (and children) are all the same objects as last time is returned as the
 * same object, so memoised rows skip the render. Pure and import-free, so
 * `node --test` can run it.
 */

export interface RowItem {
  itemId: string;
  kind: string;
  text: string | null;
  status?: string;
  isError?: boolean;
  /** Set once a tool's result has arrived. */
  resultBytes?: number | null;
  toolName?: string | null;
  /** The Task/Agent call whose subagent made this item. */
  parentToolUseId?: string | null;
}

/** Subagent items by the id of the call that spawned them, oldest first; nested subagents included. */
export type Children<T> = ReadonlyMap<string, readonly T[]>;

const NO_CHILDREN: Children<never> = new Map();

export type Row<T extends RowItem> =
  | { type: "user"; key: string; items: readonly T[] }
  | { type: "text"; key: string; items: readonly T[]; text: string }
  | { type: "tools"; key: string; items: readonly T[]; children: Children<T> }
  | { type: "plan"; key: string; items: readonly T[] }
  | { type: "note"; key: string; items: readonly T[] }
  | { type: "result"; key: string; items: readonly T[] };

export interface Rows<T extends RowItem> {
  rows: readonly Row<T>[];
  byKey: ReadonlyMap<string, Row<T>>;
}

export const EMPTY_ROWS: Rows<never> = { rows: [], byKey: new Map() };

type Group = "user" | "text" | "tools" | "plan" | "note" | "result";

/** Tool names that spawn a subagent. */
export const SUBAGENT_TOOLS: readonly string[] = ["Task", "Agent"];

function groupOf(it: RowItem): Group | null {
  switch (it.kind) {
    case "user_message": return "user";
    case "assistant_text": return "text";
    case "tool": return it.toolName === "ExitPlanMode" ? "plan" : "tools";
    case "todo_list": return "tools";
    case "system_note": return "note";
    case "result": return "result";
    default: return null;
  }
}

function sameItems<T>(a: readonly T[], b: readonly T[]): boolean {
  return a.length === b.length && a.every((x, i) => x === b[i]);
}

function sameChildren<T>(a: Children<T>, b: Children<T>): boolean {
  if (a.size !== b.size) return false;
  for (const [k, list] of b) {
    const old = a.get(k);
    if (!old || !sameItems(old, list)) return false;
  }
  return true;
}

function build<T extends RowItem>(type: Group, items: T[], children: Children<T>): Row<T> {
  const key = items[0].itemId;
  switch (type) {
    case "text": return { type, key, items, text: items.map((it) => it.text ?? "").join("") };
    case "tools": return { type, key, items, children };
    default: return { type, key, items: [items[0]] };
  }
}

/** Main-flow items, and subagent items by parent; a child whose parent is not loaded (an older page) stays in the main flow. */
function splitChildren<T extends RowItem>(items: readonly T[]): { top: T[]; kids: Map<string, T[]> } {
  const ids = new Set(items.map((it) => it.itemId));
  const top: T[] = [];
  const kids = new Map<string, T[]>();
  for (const it of items) {
    const p = it.parentToolUseId;
    if (p && p !== it.itemId && ids.has(p)) {
      const list = kids.get(p);
      if (list) list.push(it);
      else kids.set(p, [it]);
    } else top.push(it);
  }
  return { top, kids };
}

/** The children lists under a row's items, at every depth. */
function descendants<T extends RowItem>(items: readonly T[], kids: Map<string, T[]>): Children<T> {
  if (kids.size === 0) return NO_CHILDREN;
  const out = new Map<string, readonly T[]>();
  const stack = items.map((it) => it.itemId);
  while (stack.length) {
    const id = stack.pop() as string;
    const list = kids.get(id);
    if (!list || out.has(id)) continue;
    out.set(id, list);
    for (const c of list) stack.push(c.itemId);
  }
  return out.size ? out : NO_CHILDREN;
}

export function deriveRows<T extends RowItem>(items: readonly T[], prev: Rows<T>): Rows<T> {
  const { top, kids } = splitChildren(items);
  const groups: { type: Group; items: T[] }[] = [];
  for (const it of top) {
    const type = groupOf(it);
    if (type === null) continue;
    const last = groups[groups.length - 1];
    if (last && last.type === type && (type === "text" || type === "tools")) last.items.push(it);
    else groups.push({ type, items: [it] });
  }
  const rows: Row<T>[] = [];
  const byKey = new Map<string, Row<T>>();
  for (const g of groups) {
    const old = prev.byKey.get(g.items[0].itemId);
    const children = g.type === "tools" ? descendants(g.items, kids) : NO_CHILDREN;
    const same = old && old.type === g.type && sameItems(old.items, g.items) && (old.type !== "tools" || sameChildren(old.children, children));
    const row = old && same ? old : build(g.type, g.items, children);
    rows.push(row);
    byKey.set(row.key, row);
  }
  const unchanged = rows.length === prev.rows.length && rows.every((r, i) => r === prev.rows[i]);
  return unchanged ? prev : { rows, byKey };
}

/**
 * How much tool activity the transcript shows (per device): everything;
 * only calls still running or failed; or Zen, which keeps user and
 * assistant messages, failed calls, warnings and the result.
 */
export type ToolVisibility = "all" | "hideSuccessful" | "zen";

export const TOOL_VISIBILITIES: readonly ToolVisibility[] = ["all", "hideSuccessful", "zen"];

/** The steps a subagent shows under its call: its text and tool calls (thinking is not shown). */
export function subagentSteps<T extends RowItem>(children: Children<T>, callId: string): readonly T[] {
  return (children.get(callId) ?? []).filter((it) => it.kind === "assistant_text" || it.kind === "tool" || it.kind === "todo_list");
}

/** The row holds the item, directly or as a subagent step under one of its calls. */
export function rowHolds<T extends RowItem>(row: Row<T>, itemId: string): boolean {
  if (row.items.some((it) => it.itemId === itemId)) return true;
  if (row.type !== "tools") return false;
  for (const list of row.children.values()) if (list.some((it) => it.itemId === itemId)) return true;
  return false;
}

/** The call in `items` whose subagent made `itemId`, at any depth; null when it is not a subagent step. */
export function subagentCallOf<T extends RowItem>(items: readonly T[], children: Children<T>, itemId: string): string | null {
  for (const it of items) {
    const list = children.get(it.itemId);
    if (list && (list.some((c) => c.itemId === itemId) || subagentCallOf(list, children, itemId) !== null)) return it.itemId;
  }
  return null;
}

const finishedOk = (it: RowItem) => it.resultBytes !== null && it.resultBytes !== undefined && !it.isError;

/** Last filter result per tools row, so an unchanged row filters to the same object. */
const filtered = new WeakMap<object, { mode: ToolVisibility; row: Row<RowItem> | null }>();

function visibleRow<T extends RowItem>(r: Row<T>, mode: ToolVisibility): Row<T> | null {
  if (r.type === "note") return mode === "zen" && r.items[0].status === "init" ? null : r;
  if (r.type !== "tools") return r;
  const hit = filtered.get(r);
  if (hit && hit.mode === mode) return hit.row as Row<T> | null;
  const items = r.items.filter((it) => (mode === "zen" ? it.isError === true : !finishedOk(it)));
  const row: Row<T> | null = items.length === r.items.length ? r : items.length ? { ...r, items } : null;
  filtered.set(r, { mode, row: row as Row<RowItem> | null });
  return row;
}

/**
 * The rows to draw under a visibility mode, filtered after grouping so
 * hidden calls never glue the text around them together. A tools row keeps
 * its key (its first call, hidden or not), so its open state survives calls
 * finishing; "all" returns `rows` itself.
 */
export function visibleRows<T extends RowItem>(rows: readonly Row<T>[], mode: ToolVisibility): readonly Row<T>[] {
  if (mode === "all") return rows;
  const out: Row<T>[] = [];
  for (const r of rows) {
    const v = visibleRow(r, mode);
    if (v) out.push(v);
  }
  return out;
}
