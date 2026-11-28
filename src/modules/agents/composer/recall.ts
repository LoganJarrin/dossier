/**
 * ArrowUp prompt recall: the thread's earlier prompts, and a cursor that
 * steps through them. Pure and import-free, so `node --test` can run it.
 */

export interface RecallRun {
  prompt: string;
  /** The run's cached transcript items, or undefined when it is not loaded. */
  items?: readonly { kind: string; text?: string | null }[];
}

/**
 * The prompts sent in a thread, oldest first: each run's own prompt, then
 * the user messages among its loaded items (steers; the opening prompt may
 * be among them or paged out); repeats in a row are kept once.
 */
export function promptHistory(runs: readonly RecallRun[]): string[] {
  const out: string[] = [];
  const push = (p: string | null | undefined) => {
    const t = (p ?? "").trim();
    if (t && out[out.length - 1] !== t) out.push(t);
  };
  for (const r of runs) {
    push(r.prompt);
    for (const it of r.items ?? []) if (it.kind === "user_message") push(it.text);
  }
  return out;
}

/** Where recall is: null when not recalling, else the index into the history being shown. */
export type RecallCursor = number | null;

export interface RecallStep {
  cursor: RecallCursor;
  text: string;
}

/**
 * One ↑ or ↓ press. ↑ starts at the newest prompt and stops at the oldest;
 * ↓ moves toward the newest and past it back to an empty box. Returns null
 * when the press is not recall's to handle (a typed draft, ↓ while not
 * recalling, an empty history), so the textarea moves its caret as usual.
 */
export function recallStep(history: readonly string[], cursor: RecallCursor, text: string, dir: "up" | "down"): RecallStep | null {
  const recalling = cursor !== null && history[cursor] === text;
  if (!recalling && text !== "") return null;
  if (!history.length) return null;
  if (dir === "up") {
    const next = recalling ? Math.max(0, (cursor as number) - 1) : history.length - 1;
    return { cursor: next, text: history[next] };
  }
  if (!recalling) return null;
  const next = (cursor as number) + 1;
  return next < history.length ? { cursor: next, text: history[next] } : { cursor: null, text: "" };
}
