/**
 * Lazy, cached reads of an item's `inputJson`: each item object is parsed at
 * most once, and only when a row that shows it renders. A live patch makes a
 * new object for the changed item only, so other items keep their parse.
 */

type Json = Record<string, unknown>;

const parsed = new WeakMap<object, Json | null>();

export function inputOf(item: { inputJson: string | null }): Json | null {
  if (parsed.has(item)) return parsed.get(item) ?? null;
  let v: Json | null = null;
  if (item.inputJson) {
    try {
      const j: unknown = JSON.parse(item.inputJson);
      v = j && typeof j === "object" && !Array.isArray(j) ? (j as Json) : null;
    } catch {
      v = null;
    }
  }
  parsed.set(item, v);
  return v;
}

export interface Todo {
  content: string;
  status: "pending" | "in_progress" | "completed";
}

const NO_TODOS: Todo[] = [];

/** The main agent's newest TodoWrite list among the items (the task-progress card); one shared empty list when there is none, so a state update with it bails out. */
export function latestTodos(items: readonly { kind: string; inputJson: string | null; parentToolUseId?: string | null }[]): Todo[] {
  for (let i = items.length - 1; i >= 0; i--) {
    if (items[i].kind !== "todo_list" || items[i].parentToolUseId) continue;
    const todos = inputOf(items[i])?.todos;
    if (Array.isArray(todos)) return todos as Todo[];
  }
  return NO_TODOS;
}

export interface ResultMeta {
  subtype: string;
  costUsd: number | null;
  numTurns: number | null;
  durationMs: number | null;
}

export function resultMeta(item: { inputJson: string | null; status: string }): ResultMeta {
  const v = inputOf(item) ?? {};
  const num = (x: unknown) => (typeof x === "number" ? x : null);
  return {
    subtype: typeof v.subtype === "string" ? v.subtype : item.status,
    costUsd: num(v.costUsd),
    numTurns: num(v.numTurns),
    durationMs: num(v.durationMs),
  };
}
