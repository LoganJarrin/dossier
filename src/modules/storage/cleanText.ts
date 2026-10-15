/** Pure helpers for "Clean up selected" (no imports, so `node --test` can run them). */

interface RecLike {
  id: string;
  tier: "safe" | "review";
  action: string;
}

interface RunLike {
  freed: number;
  trashed: number;
  items: { state: string }[];
}

/** Below this, a free-space change is noise from other apps. */
const NOTICEABLE = 1e6;

/** Manual items (Ollama, large files) are never part of a run. */
export const isRunnable = (r: RecLike): boolean => r.action !== "manual";

/** The first selection: every runnable Safe item. Review items start unticked. */
export function defaultSelection(recs: readonly RecLike[]): Set<string> {
  return new Set(recs.filter((r) => r.tier === "safe" && isRunnable(r)).map((r) => r.id));
}

/** The selected items a run will include, in the panel's order. */
export function runnableSelected<T extends RecLike>(recs: readonly T[], selected: ReadonlySet<string>): T[] {
  return recs.filter((r) => selected.has(r.id) && isRunnable(r));
}

/** Title and detail for the result toast. Moving to the Trash frees nothing until it is emptied. */
export function resultSentence(run: RunLike, fmt: (n: number) => string): { title: string; detail?: string } {
  const failed = run.items.filter((i) => i.state === "failed").length;
  const parts: string[] = [];
  let title: string;
  if (run.freed >= NOTICEABLE) {
    title = `Freed ${fmt(run.freed)}`;
    if (run.trashed > 0) parts.push(`${fmt(run.trashed)} more is in the Trash until you empty it.`);
  } else if (run.trashed > 0) {
    title = `Moved ${fmt(run.trashed)} to the Trash`;
    parts.push("Empty the Trash to get the space back.");
  } else if (run.items.length > 0 && failed === run.items.length) {
    title = "Nothing was cleaned up";
  } else {
    title = "Cleanup finished";
  }
  if (failed > 0) parts.push(`${failed} ${failed === 1 ? "item" : "items"} could not be cleaned.`);
  return parts.length > 0 ? { title, detail: parts.join(" ") } : { title };
}
