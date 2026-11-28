/**
 * Find in thread over the loaded transcript items: user and assistant text,
 * and tool names and inputs. One hit per matching item, in run order then
 * item order. Pure and import-free, so `node --test` can run it.
 */

export interface FindItem {
  itemId: string;
  kind: string;
  text?: string | null;
  toolName?: string | null;
  inputJson?: string | null;
}

export interface FindHit {
  runId: number;
  itemId: string;
}

/** Lower-cased searchable text per item object; items are replaced, never changed, so this never goes stale. */
const haystacks = new WeakMap<object, string | null>();

export function haystack(it: FindItem): string | null {
  if (haystacks.has(it)) return haystacks.get(it) ?? null;
  let h: string | null = null;
  if (it.kind === "user_message" || it.kind === "assistant_text") h = it.text ?? null;
  else if (it.kind === "tool" || it.kind === "todo_list") h = `${it.toolName ?? ""}\n${it.inputJson ?? ""}`;
  const v = h ? h.toLowerCase() : null;
  haystacks.set(it, v);
  return v;
}

export function findHits(runs: readonly { runId: number; items: readonly FindItem[] }[], query: string): FindHit[] {
  const q = query.trim().toLowerCase();
  if (!q) return [];
  const hits: FindHit[] = [];
  for (const r of runs) {
    for (const it of r.items) {
      if (haystack(it)?.includes(q)) hits.push({ runId: r.runId, itemId: it.itemId });
    }
  }
  return hits;
}

/** `text` cut around each case-insensitive occurrence of `query`, for highlighting. */
export function splitMatches(text: string, query: string): { text: string; hit: boolean }[] {
  const q = query.trim().toLowerCase();
  if (!q) return [{ text, hit: false }];
  const lower = text.toLowerCase();
  const out: { text: string; hit: boolean }[] = [];
  let from = 0;
  for (let i = lower.indexOf(q); i >= 0; i = lower.indexOf(q, i + q.length)) {
    if (i > from) out.push({ text: text.slice(from, i), hit: false });
    out.push({ text: text.slice(i, i + q.length), hit: true });
    from = i + q.length;
  }
  if (from < text.length || !out.length) out.push({ text: text.slice(from), hit: false });
  return out;
}

/** `i` wrapped into 0..n-1; -1 when there is nothing. */
export function wrapIndex(i: number, n: number): number {
  return n ? ((i % n) + n) % n : -1;
}
